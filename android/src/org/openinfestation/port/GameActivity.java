package org.openinfestation.port;

import android.content.Intent;
import android.content.res.AssetManager;
import android.graphics.Color;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.DisplayMetrics;
import android.util.Log;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.RelativeLayout;

import com.ast.retrotouch.RetroTouchAdapter;
import com.ast.retrotouch.RetroTouchButtonShape;
import com.ast.retrotouch.RetroTouchButtonStyle;
import com.ast.retrotouch.RetroTouchColors;
import com.ast.retrotouch.RetroTouchControl;
import com.ast.retrotouch.RetroTouchIcon;
import com.ast.retrotouch.RetroTouchLayout;
import com.ast.retrotouch.RetroTouchMode;
import com.ast.retrotouch.RetroTouchNavigation;
import com.ast.retrotouch.RetroTouchView;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.libsdl.app.SDLActivity;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;

/** SDL's Android activity running the port's Rust library (SDL_main in
 * libinf_game.so, linked against libSDL2.so), with the open-source MIT
 * RetroTouch overlay for the on-screen controls. RetroTouch shows a menu
 * layout (D-pad, OK, BACK) in menus and profile menus, a results layout (SAVE,
 * CONTINUE) on the world's results page, a map-only layout (D-pad, ZOOM-,
 * ZOOM+, EXIT) on the full map, a single SKIP button during the pre-level
 * intro cutscene and on the final world's credits, a shown-menu layout
 * (D-pad, OK, BACK) while the Shipboard CPU or the docked factory shop is
 * open, an empty
 * layout while the Alien Brain's ending sequence plays, and the gameplay
 * layout during play, where a touch in a free area spawns the floating move
 * stick; other touches that miss its buttons fall through to SDL and are
 * ignored there. The layouts, their actions, colours and icon paths come
 * from assets/controls.json, which scripts/preview-controls.py also reads. */
public class GameActivity extends SDLActivity {
    private static final int SCREEN_STATE_POLL_MS = 50;
    private static final String TAG = "Infestation";
    private static final String CONTROLS_ASSET = "controls.json";
    // ControlsContext values returned by nativeControlContext.
    private static final int CONTEXT_GAMEPLAY = 0;
    private static final int CONTEXT_MENU = 1;
    private static final int CONTEXT_MAP = 2;
    private static final int CONTEXT_SHOWN_MENU = 3;
    private static final int CONTEXT_INTRO = 4;
    private static final int CONTEXT_ENDING = 5;
    private static final int CONTEXT_CREDITS = 6;
    private static final int CONTEXT_RESULTS = 7;

    private RetroTouchView retroTouch;
    private JSONObject controlsManifest;
    private int controlsWidth;
    private int controlsHeight;
    private RetroTouchLayout menuLayout;
    private RetroTouchLayout mapLayout;
    private RetroTouchLayout shownMenuLayout;
    private RetroTouchLayout resultsLayout;
    private RetroTouchLayout introLayout;
    private RetroTouchLayout endingLayout;
    private RetroTouchLayout creditsLayout;
    private Handler handler;
    private int controlContext = -1;
    private boolean screenStateKnown;
    // The floating gameplay stick lives only while one free-area touch holds it.
    // Its drag range is twice the old stick's base radius by default; the
    // manifest's floating_stick.range_scale overrides it.
    private float floatingStickSize = 0.28f;
    private float floatingStickRangeScale = 2.0f;
    private FloatingStickView floatingStickView;
    private int floatingStickPointerId = -1;
    private float floatingStickOriginX;
    private float floatingStickOriginY;
    private float floatingStickRangeRadius;
    private Method retroTouchHitControl;

    @Override
    protected String[] getLibraries() {
        // Load the Rust library with SDL2 so its JNI state callback
        // (nativeControlContext) is registered before use.
        return new String[] { "SDL2", "inf_game" };
    }

    @Override
    protected String getMainSharedObject() {
        return getContext().getApplicationInfo().nativeLibraryDir + "/libinf_game.so";
    }

    @Override
    protected String[] getArguments() {
        Intent intent = getIntent();
        ArrayList<String> args = new ArrayList<>();
        String dataRoot = intent.getStringExtra("data_root");
        if (dataRoot != null) {
            args.add("--data-root");
            args.add(dataRoot);
        }
        String filesDir = intent.getStringExtra("files_dir");
        if (filesDir != null) {
            args.add("--files-dir");
            args.add(filesDir);
        }
        String tier = intent.getStringExtra("tier");
        if (tier != null) {
            args.add("--tier");
            args.add(tier);
        }
        // The game reads the renderer and other options from settings.json;
        // only a direct launch passing an explicit renderer overrides them.
        String renderer = intent.getStringExtra("renderer");
        if (renderer != null) {
            args.add("--renderer");
            args.add(renderer);
        }
        boolean controls = intent.getBooleanExtra("on_screen_controls", true);
        args.add("--on-screen-controls");
        args.add(controls ? "1" : "0");
        if (controls) {
            // RetroTouch draws and handles every on-screen control; the Rust
            // frame loop ignores touches that reach SDL.
            args.add("--external-gameplay-controls");
        }
        String frames = intent.getStringExtra("frames");
        if (frames != null) {
            args.add("--frames");
            args.add(frames);
        }
        return args.toArray(new String[0]);
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        if (getIntent().getBooleanExtra("on_screen_controls", true)) {
            configureRetroTouch();
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (retroTouch != null) {
            if (handler == null) {
                handler = new Handler(Looper.getMainLooper());
            }
            handler.removeCallbacks(screenStatePoller);
            screenStateKnown = false;
            screenStatePoller.run();
        }
    }

    @Override
    protected void onPause() {
        if (handler != null) {
            handler.removeCallbacks(screenStatePoller);
        }
        if (retroTouch != null) {
            retroTouch.resetInputState();
            removeFloatingStick();
        }
        releaseStick();
        super.onPause();
    }

    @Override
    public boolean dispatchTouchEvent(MotionEvent event) {
        int action = event.getActionMasked();
        boolean ownsFloatingPointer = floatingStickPointerId != -1;
        if (action == MotionEvent.ACTION_DOWN || action == MotionEvent.ACTION_POINTER_DOWN) {
            prepareFloatingStick(event);
            ownsFloatingPointer |= floatingStickPointerId != -1;
        } else if (action == MotionEvent.ACTION_MOVE) {
            updateFloatingStick(event);
        }
        boolean handled = super.dispatchTouchEvent(event);
        if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_POINTER_UP) {
            int index = event.getActionIndex();
            if (event.getPointerId(index) == floatingStickPointerId) {
                removeFloatingStick();
            }
        } else if (action == MotionEvent.ACTION_CANCEL) {
            removeFloatingStick();
        }
        // A free-area touch can fall through to SDL (and return false when
        // ignored there); keep its motion stream so the stick sees its up.
        return handled || ownsFloatingPointer;
    }

    // Spawns the floating stick for a touch that misses every button (buttons
    // keep priority). Its thumb is drawn above RetroTouch and only this
    // pointer drives it; RetroTouch sees the touch as a miss or ignores it.
    private void prepareFloatingStick(MotionEvent event) {
        if (retroTouch == null || floatingStickView == null || floatingStickPointerId != -1
                || retroTouch.getMode() != RetroTouchMode.GAMEPLAY
                || retroTouch.isEditing()) {
            return;
        }
        int index = event.getActionIndex();
        float x = event.getX(index);
        float y = event.getY(index);
        int width = retroTouch.getWidth();
        int height = retroTouch.getHeight();
        if (width <= 0 || height <= 0) {
            return;
        }
        try {
            if (hitControlAt(x, y) != null) {
                return;
            }
        } catch (ReflectiveOperationException | RuntimeException error) {
            Log.e(TAG, "Could not test controls for floating stick", error);
            return;
        }
        float minDimension = Math.min(width, height);
        float baseRadius = floatingStickSize * minDimension * 0.5f;
        floatingStickOriginX = x;
        floatingStickOriginY = y;
        floatingStickRangeRadius = Math.max(1.0f, baseRadius * floatingStickRangeScale);
        floatingStickPointerId = event.getPointerId(index);
        floatingStickView.show(
                x, y,
                baseRadius * FloatingStickView.KNOB_RADIUS_FRACTION,
                floatingStickRangeRadius);
        updateStick(0.0f, 0.0f);
    }

    private void updateFloatingStick(MotionEvent event) {
        if (floatingStickPointerId == -1 || floatingStickView == null) {
            return;
        }
        int index = event.findPointerIndex(floatingStickPointerId);
        if (index < 0) {
            return;
        }
        float dx = event.getX(index) - floatingStickOriginX;
        float dy = event.getY(index) - floatingStickOriginY;
        float range = Math.max(1.0f, floatingStickRangeRadius);
        float length = (float) Math.sqrt(dx * dx + dy * dy);
        if (length > range) {
            dx *= range / length;
            dy *= range / length;
        }
        float normalizedX = dx / range;
        float normalizedY = dy / range;
        floatingStickView.moveTo(
                floatingStickOriginX + dx, floatingStickOriginY + dy,
                normalizedX, normalizedY);
        updateStick(normalizedX, normalizedY);
    }

    private void removeFloatingStick() {
        if (floatingStickPointerId == -1) {
            return;
        }
        floatingStickPointerId = -1;
        if (floatingStickView != null) {
            floatingStickView.hide();
        }
        releaseStick();
    }

    private RetroTouchControl hitControlAt(float x, float y) throws ReflectiveOperationException {
        if (retroTouchHitControl == null) {
            Method method = RetroTouchView.class.getDeclaredMethod("hitControl",
                    float.class, float.class, boolean.class);
            method.setAccessible(true);
            retroTouchHitControl = method;
        }
        return (RetroTouchControl) retroTouchHitControl.invoke(retroTouch, x, y, false);
    }

    private final Runnable screenStatePoller = new Runnable() {
        @Override
        public void run() {
            pollScreenState();
            if (handler != null && retroTouch != null) {
                handler.postDelayed(this, SCREEN_STATE_POLL_MS);
            }
        }
    };

    private void pollScreenState() {
        if (retroTouch == null) {
            return;
        }
        int nowContext = nativeControlContext();
        if (!screenStateKnown || nowContext != controlContext) {
            screenStateKnown = true;
            controlContext = nowContext;
            if (controlContext == CONTEXT_GAMEPLAY) {
                retroTouch.setMode(RetroTouchMode.GAMEPLAY);
            } else {
                retroTouch.setNavigationLayout(layoutForContext());
                if (retroTouch.getMode() != RetroTouchMode.NAVIGATION) {
                    retroTouch.setMode(RetroTouchMode.NAVIGATION);
                }
            }
            removeFloatingStick();
        }
    }

    private RetroTouchLayout layoutForContext() {
        switch (controlContext) {
            case CONTEXT_MAP:
                return mapLayout;
            case CONTEXT_SHOWN_MENU:
                return shownMenuLayout;
            case CONTEXT_RESULTS:
                return resultsLayout;
            case CONTEXT_INTRO:
                return introLayout;
            case CONTEXT_ENDING:
                return endingLayout;
            case CONTEXT_CREDITS:
                return creditsLayout;
            case CONTEXT_MENU:
            default:
                return menuLayout;
        }
    }

    /** The controls context (CONTEXT_* constant) from the Rust frame loop. */
    private static native int nativeControlContext();

    /** The floating move stick's normalized drag offset while held. */
    private static native void nativeMoveStick(float x, float y);

    /** The floating move stick's finger lifted (or the activity paused). */
    private static native void nativeReleaseMoveStick();

    // The floating move stick is an analog virtual joystick: its normalized
    // offset (x right, y down, length <= 1) feeds the game's own joystick
    // axes, so the game applies its analog dead zones and response curves.
    // The fixed on-screen buttons stay key events through RetroTouch.
    private void updateStick(float x, float y) {
        nativeMoveStick(x, y);
    }

    private void releaseStick() {
        nativeReleaseMoveStick();
    }

    private static RetroTouchColors colors(int border) {
        return new RetroTouchColors(
                Color.rgb(14, 20, 26),
                Color.rgb(42, 76, 92),
                border,
                Color.rgb(232, 243, 248))
                .withPressedColors(Color.rgb(48, 98, 116),
                        Color.rgb(238, 252, 255), Color.rgb(255, 255, 255))
                .withIconColors(Color.rgb(230, 242, 247),
                        Color.rgb(255, 255, 255), Color.rgb(255, 238, 180))
                .withBorderWidth(0.055f);
    }

    private static RetroTouchColors stickColors(int border) {
        return new RetroTouchColors(
                Color.rgb(38, 68, 96),
                Color.rgb(88, 150, 195),
                border,
                Color.rgb(232, 243, 248))
                .withPressedColors(Color.rgb(88, 150, 195),
                        Color.rgb(170, 215, 250), Color.rgb(255, 255, 255))
                .withBorderWidth(0.055f);
    }

    private void configureRetroTouch() {
        View content = getContentView();
        if (!(content instanceof ViewGroup)) {
            return;
        }
        RetroTouchView view = new RetroTouchView(this);
        view.setEditButtonVisible(false);
        view.setAvailableButtonStyles(RetroTouchButtonStyle.ICONS);
        view.setDefaultButtonStyle(RetroTouchButtonStyle.ICONS);
        try {
            controlsManifest = new JSONObject(readAsset(CONTROLS_ASSET));
            JSONObject actions = controlsManifest.getJSONObject("actions");
            Iterator<String> actionIds = actions.keys();
            while (actionIds.hasNext()) {
                String id = actionIds.next();
                JSONObject action = actions.getJSONObject(id);
                view.registerAction(id, action.getString("label"),
                        actionColors(action.getJSONArray("color")), actionIcon(action));
            }
            JSONObject floatingStick = controlsManifest.optJSONObject("floating_stick");
            if (floatingStick != null) {
                floatingStickSize = (float) floatingStick.getDouble("size");
                floatingStickRangeScale = (float) floatingStick.optDouble(
                        "range_scale", floatingStickRangeScale);
                if (!(floatingStickRangeScale > 0.0f)
                        || Float.isInfinite(floatingStickRangeScale)) {
                    throw new IllegalArgumentException("Invalid floating_stick range_scale");
                }
            }
            DisplayMetrics metrics = getResources().getDisplayMetrics();
            installLayouts(view, metrics.widthPixels, metrics.heightPixels);
        } catch (IOException | JSONException | IllegalArgumentException | IllegalStateException error) {
            Log.e(TAG, "Could not load " + CONTROLS_ASSET + "; touch controls disabled", error);
            return;
        }

        view.setListener(new RetroTouchAdapter() {
            @Override
            public void onAction(String actionId, boolean pressed) {
                int keyCode = keyCodeForAction(actionId);
                if (keyCode == 0) {
                    return;
                }
                if (pressed) {
                    SDLActivity.onNativeKeyDown(keyCode);
                } else {
                    SDLActivity.onNativeKeyUp(keyCode);
                }
            }

            @Override
            public void onMove(float x, float y) {
                updateStick(x, y);
            }
        });
        retroTouch = view;
        view.setMode(RetroTouchMode.NAVIGATION);
        view.addOnLayoutChangeListener(new View.OnLayoutChangeListener() {
            @Override
            public void onLayoutChange(View v, int left, int top, int right, int bottom,
                    int oldLeft, int oldTop, int oldRight, int oldBottom) {
                int width = right - left;
                int height = bottom - top;
                if (width <= 0 || height <= 0
                        || (width == controlsWidth && height == controlsHeight)) {
                    return;
                }
                try {
                    installLayouts(view, width, height);
                } catch (JSONException | IllegalArgumentException | IllegalStateException error) {
                    Log.e(TAG, "Could not resize " + CONTROLS_ASSET
                            + "; keeping previous controls", error);
                }
            }
        });
        ((ViewGroup) content).addView(view, new RelativeLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        floatingStickView = new FloatingStickView(this);
        ((ViewGroup) content).addView(floatingStickView, new RelativeLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
    }

    private void installLayouts(RetroTouchView view, int width, int height) throws JSONException {
        JSONObject layouts = controlsManifest.getJSONObject("layouts");
        RetroTouchLayout gameplayLayout = parseLayout(layouts.getJSONObject("gameplay"), width, height);
        menuLayout = parseLayout(layouts.getJSONObject("menu"), width, height);
        mapLayout = parseLayout(layouts.getJSONObject("map"), width, height);
        shownMenuLayout = parseLayout(layouts.getJSONObject("shown_menu"), width, height);
        resultsLayout = parseLayout(layouts.getJSONObject("results"), width, height);
        introLayout = parseLayout(layouts.getJSONObject("intro"), width, height);
        endingLayout = parseLayout(layouts.getJSONObject("ending"), width, height);
        creditsLayout = parseLayout(layouts.getJSONObject("credits"), width, height);
        controlsWidth = width;
        controlsHeight = height;
        view.setGameplayLayout(gameplayLayout);
        view.setNavigationLayout(layoutForContext());
        removeFloatingStick();
    }

    private String readAsset(String name) throws IOException {
        AssetManager assets = getAssets();
        try (InputStream input = assets.open(name)) {
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            byte[] buffer = new byte[4096];
            int read;
            while ((read = input.read(buffer)) != -1) {
                bytes.write(buffer, 0, read);
            }
            return new String(bytes.toByteArray(), StandardCharsets.UTF_8);
        }
    }

    private static RetroTouchColors actionColors(JSONArray rgb) throws JSONException {
        return colors(Color.rgb(rgb.getInt(0), rgb.getInt(1), rgb.getInt(2)));
    }

    private static RetroTouchIcon actionIcon(JSONObject action) throws JSONException {
        if (action.has("icon")) {
            switch (action.getString("icon")) {
                case "ARROW_UP":
                    return RetroTouchIcon.ARROW_UP;
                case "ARROW_DOWN":
                    return RetroTouchIcon.ARROW_DOWN;
                case "ARROW_LEFT":
                    return RetroTouchIcon.ARROW_LEFT;
                case "ARROW_RIGHT":
                    return RetroTouchIcon.ARROW_RIGHT;
                default:
                    throw new IllegalArgumentException("Unknown icon: " + action.getString("icon"));
            }
        }
        if (!action.has("icon_paths")) {
            return null;
        }
        JSONArray paths = action.getJSONArray("icon_paths");
        String[] data = new String[paths.length()];
        for (int i = 0; i < data.length; i++) {
            data[i] = paths.getString(i);
        }
        return data.length == 0 ? null : RetroTouchIcon.fromPaths(24f, data);
    }

    private static RetroTouchLayout parseLayout(JSONObject layout, int viewWidth, int viewHeight)
            throws JSONException {
        // RetroTouch 1.0.0-beta.14 draws shapes and moves sticks using
        // min(width * viewWidth, height * viewHeight), but tests round touches
        // with width * viewWidth / 2 by height * viewHeight / 2. On a non-square
        // screen width == height == size makes the touch ellipses much wider
        // than the drawn circles, so neighbors overlap (FIRE PRIMARY over MODE,
        // FIRE SECONDARY over TURBO, BACK over OK and the menu D-pad). Both
        // physical extents must therefore equal the intended diameter
        // (size * the screen's short side); the drawn geometry stays the same,
        // and both the drawing and hit-test math agree on a circle.
        float minDimension = Math.min(viewWidth, viewHeight);
        float widthUnit = minDimension / viewWidth;
        float heightUnit = minDimension / viewHeight;
        JSONArray source = layout.getJSONArray("controls");
        List<RetroTouchControl> controls = new ArrayList<>();
        for (int i = 0; i < source.length(); i++) {
            JSONObject item = source.getJSONObject(i);
            String id = item.getString("id");
            float x = (float) item.getDouble("x");
            float y = (float) item.getDouble("y");
            float size = (float) item.getDouble("size");
            RetroTouchControl control;
            if ("stick".equals(item.optString("type", "button"))) {
                JSONArray color = item.optJSONArray("color");
                int border = color == null
                        ? Color.rgb(120, 170, 225)
                        : Color.rgb(color.getInt(0), color.getInt(1), color.getInt(2));
                control = RetroTouchControl.moveStick(id, x, y, size, stickColors(border));
            } else {
                String action = item.getString("action");
                String label = item.getString("label");
                String shapeName = item.optString("shape", "");
                if (shapeName.isEmpty()) {
                    control = RetroTouchControl.button(id, action, label, x, y, size);
                } else {
                    float aspect = item.has("aspect") ? (float) item.getDouble("aspect") : 1.0f;
                    control = RetroTouchControl.button(id, action, label, x, y, size,
                            null, parseShape(shapeName), aspect);
                }
            }
            setControlExtent(control, size * widthUnit, size * heightUnit);
            controls.add(control);
        }
        return new RetroTouchLayout(layout.getString("id"), controls);
    }

    // RetroTouchControl has no public width/height setter; patch the two
    // private fields its drawing and hit-testing code reads.
    private static void setControlExtent(RetroTouchControl control, float width, float height) {
        try {
            setFloatField(control, "width", width);
            setFloatField(control, "height", height);
        } catch (ReflectiveOperationException error) {
            throw new IllegalStateException("RetroTouch control size is unavailable", error);
        }
    }

    private static void setFloatField(Object target, String name, float value)
            throws ReflectiveOperationException {
        Field field = target.getClass().getDeclaredField(name);
        field.setAccessible(true);
        field.setFloat(target, value);
    }

    private static RetroTouchButtonShape parseShape(String name) {
        switch (name) {
            case "round":
                return RetroTouchButtonShape.ROUND;
            case "rounded_rect":
                return RetroTouchButtonShape.ROUNDED_RECT;
            case "capsule":
                return RetroTouchButtonShape.CAPSULE;
            default:
                throw new IllegalArgumentException("Unknown shape: " + name);
        }
    }

    private static int keyCodeForAction(String action) {
        if (action == null) {
            return 0;
        }
        switch (action) {
            case RetroTouchNavigation.UP:
                return KeyEvent.KEYCODE_DPAD_UP;
            case RetroTouchNavigation.DOWN:
                return KeyEvent.KEYCODE_DPAD_DOWN;
            case RetroTouchNavigation.LEFT:
                return KeyEvent.KEYCODE_DPAD_LEFT;
            case RetroTouchNavigation.RIGHT:
                return KeyEvent.KEYCODE_DPAD_RIGHT;
            case "primary_fire":
                return KeyEvent.KEYCODE_Z;
            case "primary_change":
                // Android's MOVE_HOME is SDL's Home key (KEYCODE_HOME is AC_HOME).
                return KeyEvent.KEYCODE_MOVE_HOME;
            case "secondary_fire":
                return KeyEvent.KEYCODE_X;
            case "secondary_change":
                return KeyEvent.KEYCODE_PAGE_UP;
            case "mode":
                return KeyEvent.KEYCODE_CAPS_LOCK;
            case "turbo":
                return KeyEvent.KEYCODE_SPACE;
            case "beam_up":
                return KeyEvent.KEYCODE_C;
            case "beam_down":
                return KeyEvent.KEYCODE_D;
            case "map":
                return KeyEvent.KEYCODE_M;
            case "menu":
                return KeyEvent.KEYCODE_P;
            case "scanner":
                return KeyEvent.KEYCODE_V;
            case "cpu":
                return KeyEvent.KEYCODE_TAB;
            case "lights":
                return KeyEvent.KEYCODE_L;
            case "camera":
                return KeyEvent.KEYCODE_F12;
            case "zoom_in":
                // Delete; SDL maps AKEYCODE_FORWARD_DEL (not KEYCODE_DEL) to it.
                return KeyEvent.KEYCODE_FORWARD_DEL;
            case "zoom_out":
                // Insert.
                return KeyEvent.KEYCODE_INSERT;
            case "accept":
                return KeyEvent.KEYCODE_ENTER;
            case "back":
            case "skip":
            case "continue":
                return KeyEvent.KEYCODE_ESCAPE;
            case "save":
                return KeyEvent.KEYCODE_S;
            default:
                return 0;
        }
    }
}
