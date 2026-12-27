package org.openinfestation.port;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ClipData;
import android.content.ContentResolver;
import android.content.Intent;
import android.content.SharedPreferences;
import android.database.Cursor;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.OpenableColumns;
import android.util.Log;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.window.OnBackInvokedDispatcher;
import android.widget.AdapterView;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.Spinner;
import android.widget.TextView;
import android.widget.Toast;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Pre-game launcher: installs from a disc image on a fresh install, then
 * shows the animated OpenInfestation banner with Play, Options and Quit.
 * Options edits the game's settings.json sidecar and the Android overlay
 * preferences, with Cancel/Save. */
public class LauncherActivity extends Activity {
    static {
        // The file check, installer and options bridges live in libinf_game.so;
        // load SDL2 first as GameActivity's SDLActivity does.
        System.loadLibrary("SDL2");
        System.loadLibrary("inf_game");
    }

    private static final String TAG = "Infestation";
    private static final String PREFS = "launcher";
    private static final String[] RENDERER_LABELS = {
        "OpenGL ES (hardware, faster)",
        "Software rasterizer (CPU reference)",
    };
    private static final String[] RENDERER_VALUES = { "opengl", "software" };
    private static final String[] TIER_LABELS = {
        "320 x 240 (fastest, default)",
        "512 x 384 (low)",
        "640 x 480 (medium)",
        "800 x 600 (high)",
        "1024 x 768 (desktop default)",
    };
    private static final String[] SCALING_LABELS = {
        "Widescreen", "Preserve 4:3", "Stretched", "Integer",
    };
    private static final String[] SCALING_VALUES = {
        "widescreen", "four-three", "stretched", "integer",
    };
    private static final String[] CAMERA_STYLES = { "Normal", "Cinematic", "Remastered" };
    private static final String[] CONTROLLER_LAYOUT_LABELS = {
        "PC original",
        "Console original (PlayStation)",
        "Remastered",
    };
    private static final String[] CONTROLLER_LAYOUT_VALUES = { "pc", "console", "remastered" };
    private static final String[] CONTROLLER_HINT_LABELS = { "Retail", "Follow last input" };
    private static final String[] CONTROLLER_HINT_VALUES = { "retail", "follow-last-input" };

    private static final int REQUEST_PICK_DISC_IMAGE = 2;
    private static final int SCREEN_LOADING = 0;
    private static final int SCREEN_INSTALL = 1;
    private static final int SCREEN_INSTALLING = 2;
    private static final int SCREEN_MAIN = 3;
    private static final int SCREEN_OPTIONS_LOADING = 4;
    private static final int SCREEN_OPTIONS = 5;

    private static final int BG = Color.rgb(14, 17, 21);
    private static final int PANEL = Color.rgb(23, 28, 35);
    private static final int TEXT = Color.rgb(236, 239, 242);
    private static final int MUTED = Color.rgb(154, 164, 178);
    private static final int ACCENT = Color.rgb(126, 176, 255);
    private static final int GOOD = Color.rgb(112, 214, 144);
    private static final int WARN = Color.rgb(240, 198, 96);
    private static final int BAD = Color.rgb(242, 118, 108);

    private SharedPreferences prefs;
    private File dataRoot;
    private File settingsFile;
    private Handler mainHandler;
    private ExecutorService worker;
    private FrameLayout screenHost;
    private AnimatedHeaderView header;
    private JSONObject report;
    private int screen = SCREEN_LOADING;
    private int operationToken;
    private boolean checking;
    private boolean installing;
    private boolean fixing;
    private boolean optionsLoading;
    private boolean optionsSaving;
    private boolean resumedOnce;

    // Installing screen.
    private TextView installingProgress;

    // Options screen widgets.
    private JSONObject optionsLoaded;
    private int optionsFiltering = 1;
    private Spinner optionsRenderer;
    private Spinner optionsTier;
    private LinearLayout optionsTierGroup;
    private Spinner optionsScaling;
    private Spinner optionsCamera;
    private SeekBar optionsEffects;
    private SeekBar optionsMusic;
    private TextView optionsEffectsValue;
    private TextView optionsMusicValue;
    private CheckBox optionsControls;
    private Spinner optionsController;
    private Spinner optionsHints;
    private CheckBox optionsControlsHint;
    private int optionsBugFixRows = 15;
    private int optionsPrototypeWorldIndex = 16;
    private int optionsPelagiaReworkIndex = 17;
    private List<CheckBox> optionsFixBoxes = new ArrayList<>();
    private Button optionsSaveButton;
    private Button optionsCancelButton;

    private native String nativeCheckFiles(String dataRoot, String settingsPath);
    private native String nativeInstallImage(String imagePath, String destination,
            String settingsPath);
    private native String nativeLoadOptions(String dataRoot, String settingsPath);
    private native String nativeSaveOptions(String dataRoot, String settingsPath,
            String optionsJson);
    private native String nativeFixSettings(String dataRoot, String settingsPath);

    /** Called from native installation progress messages on the worker thread. */
    public void onNativeProgress(final String message) {
        runOnUiThread(() -> {
            if (screen == SCREEN_INSTALLING && installingProgress != null && message != null) {
                installingProgress.setText(message);
            }
        });
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        prefs = getSharedPreferences(PREFS, MODE_PRIVATE);
        mainHandler = new Handler(Looper.getMainLooper());
        worker = Executors.newSingleThreadExecutor(runnable -> {
            Thread thread = new Thread(runnable, "infestation-launcher");
            thread.setDaemon(true);
            return thread;
        });
        settingsFile = new File(getFilesDir(), "settings.json");
        dataRoot = initialRoot();
        dataRoot.mkdirs();
        if (prefs.getString("data_root", null) == null) {
            prefs.edit().putString("data_root", dataRoot.getAbsolutePath()).apply();
        }
        buildRoot();
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::handleBack);
        }
        startCheck(true);
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (!resumedOnce) {
            resumedOnce = true;
            return;
        }
        if (screen == SCREEN_INSTALL && !installing && !checking && !fixing) {
            showInstallScreen(null);
        } else if (screen == SCREEN_MAIN && !installing && !checking && !fixing
                && !optionsSaving) {
            startCheck(false);
        }
    }

    @Override
    protected void onDestroy() {
        operationToken++;
        worker.shutdownNow();
        mainHandler.removeCallbacksAndMessages(null);
        super.onDestroy();
    }

    @Override
    public void onBackPressed() {
        handleBack();
    }

    /** Back: ignore while installing, cancel options, otherwise leave the launcher. */
    private void handleBack() {
        if (screen == SCREEN_INSTALLING) {
            Toast.makeText(this, "Installing the game files...", Toast.LENGTH_SHORT).show();
            return;
        }
        if (screen == SCREEN_OPTIONS) {
            if (optionsSaving) {
                Toast.makeText(this, "Saving options...", Toast.LENGTH_SHORT).show();
                return;
            }
            cancelOptions();
            return;
        }
        if (screen == SCREEN_OPTIONS_LOADING) {
            optionsLoading = false;
            operationToken++;
            showMainScreen(null);
            return;
        }
        finish();
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    private TextView text(String value, int color, float size) {
        TextView view = new TextView(this);
        view.setText(value);
        view.setTextColor(color);
        view.setTextSize(size);
        return view;
    }

    private TextView titleText(String value, int color, float size) {
        TextView view = text(value, color, size);
        view.setTypeface(Typeface.DEFAULT_BOLD);
        return view;
    }

    private TextView section(String title) {
        TextView view = titleText(title, ACCENT, 14);
        view.setPadding(0, dp(18), 0, dp(6));
        return view;
    }

    private TextView note(String value) {
        TextView view = text(value, MUTED, 12);
        view.setLineSpacing(dp(2), 1f);
        return view;
    }

    private Button button(String label, int color, View.OnClickListener listener) {
        Button button = new Button(this);
        button.setText(label);
        button.setTextColor(TEXT);
        button.setTextSize(15);
        button.setAllCaps(false);
        button.setPadding(dp(12), dp(10), dp(12), dp(10));
        GradientDrawable shape = new GradientDrawable();
        shape.setColor(color);
        shape.setCornerRadius(dp(10));
        button.setBackground(shape);
        button.setOnClickListener(listener);
        return button;
    }

    private GradientDrawable panelBackground() {
        GradientDrawable shape = new GradientDrawable();
        shape.setColor(PANEL);
        shape.setCornerRadius(dp(10));
        shape.setStroke(dp(1), Color.rgb(47, 58, 74));
        return shape;
    }

    private LinearLayout panel() {
        LinearLayout panel = new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        panel.setBackground(panelBackground());
        panel.setPadding(dp(12), dp(10), dp(12), dp(10));
        return panel;
    }

    private LinearLayout.LayoutParams matchWrap() {
        return new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
    }

    private LinearLayout.LayoutParams withTop(int height, int top) {
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, height);
        params.setMargins(0, dp(top), 0, 0);
        return params;
    }

    private CheckBox checkbox(String label, boolean checked) {
        CheckBox box = new CheckBox(this);
        box.setText(label);
        box.setTextColor(TEXT);
        box.setTextSize(14);
        box.setChecked(checked);
        box.setPadding(0, dp(2), 0, dp(2));
        return box;
    }

    private Spinner spinner(String[] labels, int selected) {
        Spinner spinner = new Spinner(this);
        ArrayAdapter<String> adapter = new ArrayAdapter<>(
                this, android.R.layout.simple_spinner_item, labels);
        adapter.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
        spinner.setAdapter(adapter);
        spinner.setBackground(panelBackground());
        spinner.setPadding(dp(10), dp(6), dp(10), dp(6));
        spinner.setSelection(clamp(selected, 0, labels.length - 1), false);
        return spinner;
    }

    private void addSpinnerRow(LinearLayout parent, String label, Spinner spinner) {
        TextView title = text(label, MUTED, 13);
        title.setPadding(0, dp(10), 0, dp(2));
        parent.addView(title);
        parent.addView(spinner, matchWrap());
    }

    private File defaultRetailDir() {
        File external = getExternalFilesDir(null);
        if (external != null) {
            return new File(external, "retail");
        }
        return new File(getFilesDir(), "retail");
    }

    private File initialRoot() {
        String saved = prefs.getString("data_root", null);
        if (saved != null && !saved.trim().isEmpty()) {
            return new File(saved.trim());
        }
        return defaultRetailDir();
    }

    private void buildRoot() {
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(BG);
        header = new AnimatedHeaderView(this);
        root.addView(header, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        screenHost = new FrameLayout(this);
        root.addView(screenHost, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));
        root.setOnApplyWindowInsetsListener((view, insets) -> {
            view.setPadding(
                    insets.getSystemWindowInsetLeft(),
                    insets.getSystemWindowInsetTop(),
                    insets.getSystemWindowInsetRight(),
                    insets.getSystemWindowInsetBottom());
            return insets;
        });
        setContentView(root);
    }

    private void setScreenView(View view) {
        screenHost.removeAllViews();
        screenHost.addView(view, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
    }

    private void showLoadingScreen(String message) {
        screen = SCREEN_LOADING;
        installingProgress = null;
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setGravity(Gravity.CENTER);
        box.setPadding(dp(24), dp(24), dp(24), dp(24));
        ProgressBar progress = new ProgressBar(this);
        box.addView(progress);
        TextView label = titleText(message, TEXT, 18);
        label.setGravity(Gravity.CENTER);
        box.addView(label, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 14));
        TextView path = note("Folder: " + dataRoot.getAbsolutePath());
        path.setGravity(Gravity.CENTER);
        box.addView(path, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 8));
        setScreenView(box);
    }

    private void startCheck(boolean showLoading) {
        if (installing || fixing || optionsSaving || optionsLoading || checking) {
            return;
        }
        checking = true;
        final int token = ++operationToken;
        if (showLoading) {
            showLoadingScreen("Checking game files...");
        }
        worker.execute(() -> {
            String json = nativeCheckFiles(
                    dataRoot.getAbsolutePath(), settingsFile.getAbsolutePath());
            mainHandler.post(() -> {
                if (token != operationToken) {
                    return;
                }
                checking = false;
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                handleCheckResult(parseJson(json));
            });
        });
    }

    private void handleCheckResult(JSONObject result) {
        if (result == null || !result.optBoolean("ok")) {
            String error = result != null ? result.optString("error", "Unknown error")
                    : "The launcher returned an unreadable check result";
            report = null;
            showInstallScreen(error);
            return;
        }
        report = result.optJSONObject("report");
        routeFromReport(null);
    }

    private void routeFromReport(JSONObject installResult) {
        if (report == null) {
            showInstallScreen(null);
            return;
        }
        if (report.optBoolean("ready") || report.optBoolean("only_settings_broken")) {
            showMainScreen(installResult);
        } else {
            showInstallScreen(null);
        }
    }

    private void showInstallScreen(String error) {
        screen = SCREEN_INSTALL;
        installingProgress = null;
        optionsLoaded = null;
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        LinearLayout content = new LinearLayout(this);
        content.setOrientation(LinearLayout.VERTICAL);
        content.setPadding(dp(22), dp(12), dp(22), dp(24));
        scroll.addView(content, new ScrollView.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        content.addView(titleText("Install Infestation", TEXT, 26));
        TextView intro = text(
                "Choose your Infestation disc image (.img, .ccd, .cue or .iso) from Downloads. "
                        + "The game files, title video and music tracks are copied into the "
                        + "app's folder automatically. Infestation.img can be selected on its "
                        + "own; for .ccd or .cue, select its .img or .bin companion too.",
                MUTED, 14);
        intro.setLineSpacing(dp(2), 1f);
        content.addView(intro, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 6));

        if (error != null && !error.isEmpty()) {
            LinearLayout failed = panel();
            failed.addView(titleText("Could not install", BAD, 14));
            TextView detail = text(error, BAD, 13);
            detail.setLineSpacing(dp(2), 1f);
            failed.addView(detail, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 4));
            content.addView(failed, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 10));
        }

        if (report != null && !report.optBoolean("ready")
                && !report.optBoolean("only_settings_broken")) {
            LinearLayout status = panel();
            status.addView(titleText("Game files not ready", WARN, 14));
            String description = report.optString("description", "");
            int newline = description.indexOf('\n');
            String firstLine = newline >= 0 ? description.substring(0, newline) : description;
            status.addView(text(firstLine, MUTED, 13),
                    withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 4));
            status.addView(text(
                    "Choose a disc image to copy the game files into the install folder. "
                            + "Damaged or missing files are replaced; the old ones are kept "
                            + "in infestation-backups/.",
                    MUTED, 12), withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 4));
            content.addView(status, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 10));
        }

        LinearLayout destination = panel();
        destination.addView(text("Install folder", MUTED, 12));
        TextView path = text(dataRoot.getAbsolutePath(), TEXT, 13);
        destination.addView(path, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 2));
        content.addView(destination, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 12));

        Button choose = button("Choose disc image...", Color.rgb(40, 92, 140),
                view -> chooseDiscImage());
        choose.setTextSize(20);
        choose.setTypeface(Typeface.DEFAULT_BOLD);
        content.addView(choose, withTop(dp(64), 18));

        content.addView(note(
                "Supported: CloneCD (.img on its own, or .ccd with .img), CUE/BIN (.cue + "
                        + ".bin), ISO (.iso). ISO images hold no music. Files already in the "
                        + "install folder are kept in infestation-backups/ when replaced."),
                withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 8));

        Button quit = button("Quit", Color.rgb(70, 43, 48), view -> finishAffinity());
        content.addView(quit, withTop(dp(48), 14));
        setScreenView(scroll);
    }

    private void showInstallingScreen(String imageLabel) {
        screen = SCREEN_INSTALLING;
        LinearLayout content = new LinearLayout(this);
        content.setOrientation(LinearLayout.VERTICAL);
        content.setGravity(Gravity.CENTER);
        content.setPadding(dp(24), dp(24), dp(24), dp(24));
        TextView installingTitle = titleText("Installing Infestation", TEXT, 24);
        installingTitle.setGravity(Gravity.CENTER);
        content.addView(installingTitle);
        TextView intro = text("Copying game files and music tracks from the disc image...",
                MUTED, 14);
        intro.setGravity(Gravity.CENTER);
        content.addView(intro, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 6));

        LinearLayout imagePanel = panel();
        imagePanel.addView(text("Disc image", MUTED, 12));
        TextView imagePath = text(imageLabel, TEXT, 13);
        imagePanel.addView(imagePath, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 2));
        content.addView(imagePanel, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 14));

        ProgressBar progress = new ProgressBar(this);
        content.addView(progress, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 18));

        installingProgress = titleText("Reading the disc image...", TEXT, 15);
        installingProgress.setGravity(Gravity.CENTER);
        content.addView(installingProgress, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 10));
        TextView keep = note("Keep the app open until the copy completes.");
        keep.setGravity(Gravity.CENTER);
        content.addView(keep, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 8));
        setScreenView(content);
    }

    private void showMainScreen(JSONObject installResult) {
        screen = SCREEN_MAIN;
        installingProgress = null;
        optionsLoaded = null;
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        LinearLayout content = new LinearLayout(this);
        content.setOrientation(LinearLayout.VERTICAL);
        content.setGravity(Gravity.CENTER_HORIZONTAL);
        content.setPadding(dp(24), dp(12), dp(24), dp(14));
        scroll.addView(content, new ScrollView.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        boolean ready = report != null && report.optBoolean("ready");
        boolean settingsBroken = report != null && report.optBoolean("only_settings_broken");
        TextView status = titleText(ready || settingsBroken ? "Game files OK" : "Game files not ready",
                ready || settingsBroken ? GOOD : BAD, 26);
        status.setGravity(Gravity.CENTER);
        content.addView(status);

        if (report != null) {
            TextView detail = text(describeInstall(report), MUTED, 14);
            detail.setGravity(Gravity.CENTER);
            content.addView(detail, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 4));
            TextView path = note("Folder: " + dataRoot.getAbsolutePath());
            path.setGravity(Gravity.CENTER);
            content.addView(path, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 4));
        }

        if (installResult != null) {
            LinearLayout summary = panel();
            summary.addView(titleText("Installed from disc image", ACCENT, 13));
            TextView summaryText = text(describeInstallResult(installResult), MUTED, 12);
            summaryText.setLineSpacing(dp(2), 1f);
            summary.addView(summaryText, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 3));
            content.addView(summary, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 10));
        }

        if (settingsBroken) {
            JSONObject health = report.optJSONObject("settings");
            String kind = health != null ? health.optString("kind", "") : "";
            LinearLayout warning = panel();
            warning.addView(titleText("Settings file problem", BAD, 14));
            TextView problem = text(describeSettingsProblem(health), TEXT, 13);
            problem.setLineSpacing(dp(2), 1f);
            warning.addView(problem, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 4));
            content.addView(warning, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 12));

            String label = "unreadable".equals(kind) ? "Reset settings" : "Repair settings";
            Button fix = button(label, Color.rgb(120, 82, 38), view -> fixSettings());
            fix.setTextSize(19);
            fix.setTypeface(Typeface.DEFAULT_BOLD);
            content.addView(fix, withTop(dp(54), 14));
        } else {
            Button play = button("Play", Color.rgb(31, 122, 76), view -> play());
            play.setTextSize(22);
            play.setTypeface(Typeface.DEFAULT_BOLD);
            content.addView(play, withTop(dp(58), 14));

            Button options = button("Options", Color.rgb(43, 54, 70), view -> openOptions());
            options.setTextSize(17);
            options.setTypeface(Typeface.DEFAULT_BOLD);
            content.addView(options, withTop(dp(48), 8));
        }

        Button quit = button("Quit", Color.rgb(70, 43, 48), view -> finishAffinity());
        content.addView(quit, withTop(dp(44), 8));
        setScreenView(scroll);
    }

    private String describeInstallResult(JSONObject result) {
        int written = result.optInt("files_written", 0);
        int total = result.optInt("files_total", 0);
        StringBuilder out = new StringBuilder();
        out.append("Wrote ").append(written).append(" of ").append(total).append(" game files.");
        JSONObject music = result.optJSONObject("music");
        if (music != null) {
            out.append("\n");
            if (music.optBoolean("ok")) {
                out.append(music.optString("summary", ""));
            } else {
                String error = music.optString("error", "No music.");
                int newline = error.indexOf('\n');
                if (newline >= 0) {
                    error = error.substring(0, newline);
                }
                out.append("Music: ").append(error);
            }
        }
        String backup = result.optString("backup", "");
        if (!backup.isEmpty()) {
            out.append("\nReplaced files kept in ").append(backup).append('.');
        }
        return out.toString();
    }

    private String describeInstall(JSONObject reportObj) {
        StringBuilder out = new StringBuilder();
        out.append("Checked ").append(reportObj.optInt("checked_overlays", 0)).append(" overlays");
        JSONArray music = reportObj.optJSONArray("music_tracks");
        int totalMusic = Math.max(1, reportObj.optInt("music_total", 8));
        if (music != null) {
            int count = music.length();
            if (count == 0) {
                out.append(" - no music tracks");
            } else if (count >= totalMusic) {
                out.append(" - all ").append(totalMusic).append(" music tracks");
            } else {
                out.append(" - ").append(count).append(" of ").append(totalMusic)
                        .append(" music tracks");
            }
        }
        if (!reportObj.optBoolean("title_video", false)) {
            out.append(" - title video unavailable");
        }
        return out.toString();
    }

    private String describeSettingsProblem(JSONObject health) {
        if (health == null) {
            return "settings.json cannot be read. Reset it to start from the original settings.";
        }
        String kind = health.optString("kind", "");
        if ("unreadable".equals(kind)) {
            return "settings.json cannot be read: " + health.optString("error", "unknown error")
                    + "\n\nReset settings keeps the old file as settings.json.broken, and the "
                    + "game starts from the original settings.";
        }
        StringBuilder out = new StringBuilder(
                "settings.json is malformed and stops the game from starting.");
        JSONArray problems = health.optJSONArray("problems");
        if (problems != null) {
            for (int i = 0; i < problems.length(); i++) {
                out.append("\n- ").append(problems.optString(i));
            }
        }
        out.append("\n\nRepair settings keeps the old file as settings.json.broken and "
                + "repairs the fields this build can read.");
        return out.toString();
    }

    private void fixSettings() {
        if (fixing || installing || report == null) {
            return;
        }
        JSONObject health = report.optJSONObject("settings");
        boolean reset = health != null && "unreadable".equals(health.optString("kind", ""));
        final boolean isReset = reset;
        fixing = true;
        checking = false;
        final int token = ++operationToken;
        showLoadingScreen(isReset ? "Resetting settings..." : "Repairing settings...");
        worker.execute(() -> {
            String json = nativeFixSettings(
                    dataRoot.getAbsolutePath(), settingsFile.getAbsolutePath());
            mainHandler.post(() -> {
                if (token != operationToken) {
                    return;
                }
                fixing = false;
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                JSONObject result = parseJson(json);
                if (result == null || !result.optBoolean("ok")) {
                    showMainScreen(null);
                    String error = result != null ? result.optString("error", "Unknown error")
                            : "The native repair returned an unreadable result";
                    showMessage("Could not fix settings", error);
                    return;
                }
                String action = result.optString("action", "none");
                String message;
                if ("repair".equals(action)) {
                    message = "Settings repaired";
                } else if ("reset".equals(action)) {
                    message = "Settings reset";
                } else {
                    message = "Settings are already valid";
                }
                Toast.makeText(this, message, Toast.LENGTH_LONG).show();
                startCheck(true);
            });
        });
    }

    private void play() {
        if (report == null || !report.optBoolean("ready")) {
            return;
        }
        prefs.edit().putString("data_root", dataRoot.getAbsolutePath()).apply();
        boolean controls = prefs.getBoolean("on_screen_controls", true);
        int tier = clamp(prefs.getInt("tier", 0), 0, TIER_LABELS.length - 1);
        Intent intent = new Intent(this, GameActivity.class);
        intent.putExtra("data_root", dataRoot.getAbsolutePath());
        intent.putExtra("files_dir", getFilesDir().getAbsolutePath());
        intent.putExtra("tier", String.valueOf(tier));
        intent.putExtra("on_screen_controls", controls);
        startActivity(intent);
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode != REQUEST_PICK_DISC_IMAGE || resultCode != RESULT_OK || data == null) {
            return;
        }
        List<Uri> uris = new ArrayList<>();
        ClipData clips = data.getClipData();
        if (clips != null) {
            for (int i = 0; i < clips.getItemCount(); i++) {
                Uri uri = clips.getItemAt(i).getUri();
                if (uri != null) {
                    uris.add(uri);
                }
            }
        } else if (data.getData() != null) {
            uris.add(data.getData());
        }
        if (uris.isEmpty()) {
            showMessage("No disc image chosen",
                    "Select the Infestation disc image (.ccd, .cue or .iso).");
            return;
        }
        startDiscImageImport(uris);
    }

    private void chooseDiscImage() {
        if (installing || fixing) {
            return;
        }
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("*/*");
        intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
        intent.putExtra(Intent.EXTRA_LOCAL_ONLY, true);
        try {
            startActivityForResult(intent, REQUEST_PICK_DISC_IMAGE);
        } catch (Exception error) {
            showMessage("Cannot open file picker", error.toString());
        }
    }

    private void startDiscImageImport(List<Uri> uris) {
        if (installing || fixing) {
            return;
        }
        installing = true;
        checking = false;
        fixing = false;
        final int token = ++operationToken;
        StringBuilder labels = new StringBuilder();
        for (Uri uri : uris) {
            if (labels.length() > 0) {
                labels.append(", ");
            }
            labels.append(displayName(uri));
        }
        showInstallingScreen(labels.toString());
        final List<Uri> selected = new ArrayList<>(uris);
        worker.execute(() -> {
            File importDir = new File(getCacheDir(), "disc-import-" + token);
            String json = null;
            String error = null;
            try {
                deleteTree(importDir);
                if (!importDir.mkdirs()) {
                    throw new IOException("Cannot prepare " + importDir.getAbsolutePath());
                }
                List<File> copied = new ArrayList<>();
                for (Uri uri : selected) {
                    String name = uniqueName(importDir, displayName(uri));
                    onNativeProgress("Copying " + name + "...");
                    File target = new File(importDir, name);
                    copySelectedFile(uri, target);
                    copied.add(target);
                }
                File sheet = findDiscSheet(copied);
                onNativeProgress("Reading the disc image...");
                json = nativeInstallImage(
                        sheet.getAbsolutePath(),
                        dataRoot.getAbsolutePath(),
                        settingsFile.getAbsolutePath());
            } catch (Exception failure) {
                error = failure.getMessage() != null ? failure.getMessage() : failure.toString();
            } finally {
                deleteTree(importDir);
            }
            final String resultJson = json;
            final String failure = error;
            mainHandler.post(() -> {
                if (token != operationToken) {
                    return;
                }
                installing = false;
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                if (failure != null) {
                    showInstallScreen(null);
                    showMessage("Installation failed", failure);
                    return;
                }
                handleInstallResult(parseJson(resultJson));
            });
        });
    }

    private String displayName(Uri uri) {
        String name = null;
        try (Cursor cursor = getContentResolver().query(
                uri, new String[] { OpenableColumns.DISPLAY_NAME }, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) {
                int column = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (column >= 0) {
                    name = cursor.getString(column);
                }
            }
        } catch (Exception ignored) {
        }
        if (name == null || name.trim().isEmpty()) {
            name = uri.getLastPathSegment();
        }
        if (name == null || name.trim().isEmpty()) {
            name = "disc-image";
        }
        name = name.replace('/', '_').replace('\\', '_').trim();
        while (name.startsWith(".")) {
            name = "_" + name.substring(1);
        }
        return name.isEmpty() ? "disc-image" : name;
    }

    private String uniqueName(File directory, String name) {
        if (!new File(directory, name).exists()) {
            return name;
        }
        int dot = name.lastIndexOf('.');
        String stem = dot > 0 ? name.substring(0, dot) : name;
        String extension = dot > 0 ? name.substring(dot) : "";
        for (int number = 2; ; number++) {
            String candidate = stem + "-" + number + extension;
            if (!new File(directory, candidate).exists()) {
                return candidate;
            }
        }
    }

    private void copySelectedFile(Uri uri, File target) throws IOException {
        ContentResolver resolver = getContentResolver();
        try (InputStream input = resolver.openInputStream(uri);
             OutputStream output = new FileOutputStream(target)) {
            if (input == null) {
                throw new IOException("Cannot open " + uri);
            }
            byte[] buffer = new byte[1 << 20];
            int read;
            while ((read = input.read(buffer)) >= 0) {
                if (read > 0) {
                    output.write(buffer, 0, read);
                }
            }
        }
    }

    private File findDiscSheet(List<File> files) throws IOException {
        File ccd = null;
        File cue = null;
        File iso = null;
        File img = null;
        for (File file : files) {
            String extension = extensionOf(file.getName());
            if ("ccd".equals(extension)) {
                if (ccd != null) {
                    throw new IOException("Select one disc image at a time.");
                }
                ccd = file;
            } else if ("cue".equals(extension)) {
                if (cue != null) {
                    throw new IOException("Select one disc image at a time.");
                }
                cue = file;
            } else if ("iso".equals(extension)) {
                if (iso != null) {
                    throw new IOException("Select one disc image at a time.");
                }
                iso = file;
            } else if ("img".equals(extension)) {
                if (img != null) {
                    throw new IOException("Select one disc image at a time.");
                }
                img = file;
            }
        }
        if (ccd != null && (cue != null || iso != null)) {
            throw new IOException("Select one disc image at a time.");
        }
        if (ccd != null) {
            String wanted = stemOf(ccd.getName()) + ".img";
            boolean found = false;
            for (File file : files) {
                if (!file.equals(ccd) && file.getName().equalsIgnoreCase(wanted)) {
                    found = true;
                    break;
                }
            }
            if (!found) {
                throw new IOException("Also select " + wanted + " beside " + ccd.getName()
                        + " in the file picker, or select " + wanted + " on its own.");
            }
            return ccd;
        }
        if (cue != null && iso != null) {
            throw new IOException("Select one disc image at a time.");
        }
        if (cue != null) {
            if (files.size() < 2) {
                throw new IOException("Also select the .bin file that goes with " + cue.getName()
                        + " in the file picker.");
            }
            return cue;
        }
        if (iso != null) {
            return iso;
        }
        if (img != null) {
            return img;
        }
        throw new IOException("Choose a .img, .ccd, .cue or .iso disc image.");
    }

    private String extensionOf(String name) {
        int dot = name.lastIndexOf('.');
        return dot < 0 || dot + 1 >= name.length()
                ? "" : name.substring(dot + 1).toLowerCase(Locale.ROOT);
    }

    private String stemOf(String name) {
        int dot = name.lastIndexOf('.');
        return dot <= 0 ? name : name.substring(0, dot);
    }

    private void deleteTree(File file) {
        if (file == null || !file.exists()) {
            return;
        }
        File[] children = file.listFiles();
        if (children != null) {
            for (File child : children) {
                deleteTree(child);
            }
        }
        file.delete();
    }

    private void handleInstallResult(JSONObject result) {
        if (result == null || !result.optBoolean("ok")) {
            String error = result != null ? result.optString("error", "Unknown error")
                    : "The native installer returned an unreadable result";
            showInstallScreen(null);
            showMessage("Installation failed", error);
            return;
        }
        JSONObject installedReport = result.optJSONObject("report");
        if (installedReport == null) {
            showInstallScreen(null);
            showMessage("Installation failed", "The installer did not return a file check");
            return;
        }
        report = installedReport;
        prefs.edit().putString("data_root", dataRoot.getAbsolutePath()).apply();
        if (installedReport.optBoolean("ready") || installedReport.optBoolean("only_settings_broken")) {
            showMainScreen(result);
        } else {
            showInstallScreen("The files copied from the disc image did not pass the game's check.");
        }
    }

    private void openOptions() {
        if (report == null || !report.optBoolean("ready")) {
            return;
        }
        if (installing || fixing || optionsLoading || optionsSaving) {
            return;
        }
        optionsLoading = true;
        checking = false;
        final int token = ++operationToken;
        showLoadingScreen("Loading options...");
        screen = SCREEN_OPTIONS_LOADING;
        worker.execute(() -> {
            String json = nativeLoadOptions(
                    dataRoot.getAbsolutePath(), settingsFile.getAbsolutePath());
            mainHandler.post(() -> {
                if (token != operationToken) {
                    return;
                }
                optionsLoading = false;
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                JSONObject result = parseJson(json);
                if (result == null || !result.optBoolean("ok")) {
                    showMainScreen(null);
                    String error = result != null ? result.optString("error", "Unknown error")
                            : "The native launcher returned an unreadable options result";
                    showMessage("Could not load options", error);
                    return;
                }
                showOptionsScreen(result);
            });
        });
    }

    private void showOptionsScreen(JSONObject loaded) {
        screen = SCREEN_OPTIONS;
        optionsLoaded = loaded;
        optionsSaving = false;
        optionsLoading = false;
        optionsFixBoxes = new ArrayList<>();
        optionsBugFixRows = loaded.optInt("bug_fix_rows", 15);
        optionsPrototypeWorldIndex = loaded.optInt("fix_prototype_world", 16);
        optionsPelagiaReworkIndex = loaded.optInt("fix_pelagia_rework", 17);
        optionsFiltering = clamp(loaded.optInt("filtering", 1), 0, 6);

        LinearLayout outer = new LinearLayout(this);
        outer.setOrientation(LinearLayout.VERTICAL);
        outer.setBackgroundColor(BG);
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(false);
        LinearLayout content = new LinearLayout(this);
        content.setOrientation(LinearLayout.VERTICAL);
        content.setPadding(dp(22), dp(12), dp(22), dp(16));
        scroll.addView(content, new ScrollView.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        outer.addView(scroll, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));

        content.addView(titleText("Options", TEXT, 26));
        content.addView(note("Display, sound, controller and fixes apply when Play starts the game."),
                withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 4));

        final int rendererIndex = "software".equals(loaded.optString("renderer", "auto")) ? 1 : 0;
        final int scalingIndex = indexOf(SCALING_VALUES,
                loaded.optString("scaling", "widescreen"), 0);
        final int cameraIndex = clamp(loaded.optInt("camera_style", 0), 0, CAMERA_STYLES.length - 1);
        final int effectsVolume = clamp(loaded.optInt("effects_volume", 0), 0, 15);
        final int musicVolume = clamp(loaded.optInt("music_volume", 0), 0, 15);
        final int controllerIndex = indexOf(CONTROLLER_LAYOUT_VALUES,
                loaded.optString("controller_layout", "pc"), 0);
        final int hintsIndex = indexOf(CONTROLLER_HINT_VALUES,
                loaded.optString("controller_hints", "retail"), 0);
        final boolean controlsHint = loaded.optBoolean("controls_hint", true);
        final int tierIndex = clamp(prefs.getInt("tier", 0), 0, TIER_LABELS.length - 1);

        content.addView(section("Display"));
        optionsRenderer = spinner(RENDERER_LABELS, rendererIndex);
        addSpinnerRow(content, "Renderer", optionsRenderer);
        content.addView(note(
                "OpenGL ES draws the retail frames on the phone's GPU at screen resolution. "
                        + "The software rasterizer is the deterministic CPU reference."),
                withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 2));

        optionsTierGroup = new LinearLayout(this);
        optionsTierGroup.setOrientation(LinearLayout.VERTICAL);
        optionsTier = spinner(TIER_LABELS, tierIndex);
        addSpinnerRow(optionsTierGroup, "Software raster resolution", optionsTier);
        optionsTierGroup.addView(note(
                "The software renderer is single-threaded; 320 x 240 is fastest. "
                        + "OpenGL ES draws at screen resolution and ignores this row."),
                withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 2));
        optionsTierGroup.setVisibility(rendererIndex == 1 ? View.VISIBLE : View.GONE);
        content.addView(optionsTierGroup, matchWrap());
        optionsRenderer.setOnItemSelectedListener(new AdapterView.OnItemSelectedListener() {
            @Override
            public void onItemSelected(AdapterView<?> parent, View view, int position, long id) {
                if (optionsTierGroup != null) {
                    optionsTierGroup.setVisibility(position == 1 ? View.VISIBLE : View.GONE);
                }
            }

            @Override
            public void onNothingSelected(AdapterView<?> parent) {
            }
        });

        optionsScaling = spinner(SCALING_LABELS, scalingIndex);
        addSpinnerRow(content, "Image scaling", optionsScaling);
        content.addView(note("Widescreen shows more of the world at the sides."),
                withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 2));

        optionsCamera = spinner(CAMERA_STYLES, cameraIndex);
        addSpinnerRow(content, "Camera style", optionsCamera);

        content.addView(section("Sound"));
        optionsEffectsValue = text("Effects volume: " + effectsVolume, TEXT, 13);
        content.addView(optionsEffectsValue, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 4));
        optionsEffects = new SeekBar(this);
        optionsEffects.setMax(15);
        optionsEffects.setProgress(effectsVolume);
        optionsEffects.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override
            public void onProgressChanged(SeekBar seekBar, int progress, boolean fromUser) {
                if (optionsEffectsValue != null) {
                    optionsEffectsValue.setText("Effects volume: " + progress);
                }
            }

            @Override
            public void onStartTrackingTouch(SeekBar seekBar) {
            }

            @Override
            public void onStopTrackingTouch(SeekBar seekBar) {
            }
        });
        content.addView(optionsEffects, matchWrap());

        optionsMusicValue = text("Music volume: " + musicVolume, TEXT, 13);
        content.addView(optionsMusicValue, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 8));
        optionsMusic = new SeekBar(this);
        optionsMusic.setMax(15);
        optionsMusic.setProgress(musicVolume);
        optionsMusic.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override
            public void onProgressChanged(SeekBar seekBar, int progress, boolean fromUser) {
                if (optionsMusicValue != null) {
                    optionsMusicValue.setText("Music volume: " + progress);
                }
            }

            @Override
            public void onStartTrackingTouch(SeekBar seekBar) {
            }

            @Override
            public void onStopTrackingTouch(SeekBar seekBar) {
            }
        });
        content.addView(optionsMusic, matchWrap());

        content.addView(section("Controls"));
        optionsControls = checkbox("Show on-screen controls",
                prefs.getBoolean("on_screen_controls", true));
        content.addView(optionsControls, matchWrap());
        content.addView(note(
                "On by default for touch screens. Turn it off when playing with a physical "
                        + "gamepad (phone clip or handheld like a Retroid Pocket). In menus, swipe "
                        + "to move, tap to confirm, and tap with two fingers to go back."),
                withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 2));

        optionsController = spinner(CONTROLLER_LAYOUT_LABELS, controllerIndex);
        addSpinnerRow(content, "Controller layout", optionsController);
        optionsHints = spinner(CONTROLLER_HINT_LABELS, hintsIndex);
        addSpinnerRow(content, "Controller hints", optionsHints);
        optionsControlsHint = checkbox("Show controller hint", controlsHint);
        content.addView(optionsControlsHint, withTop(ViewGroup.LayoutParams.WRAP_CONTENT, 8));

        JSONArray fixLabels = loaded.optJSONArray("fix_labels");
        JSONArray fixValues = loaded.optJSONArray("fixes");
        if (fixLabels != null && fixLabels.length() > 0) {
            int fixCount = fixLabels.length();
            optionsBugFixRows = clamp(optionsBugFixRows, 0, fixCount);
            content.addView(section("Fixes for retail bugs"));
            content.addView(note("On by default. Turn one off to restore retail behavior."));
            for (int index = 0; index < fixCount; index++) {
                if (index == optionsBugFixRows) {
                    content.addView(section("Cheats and extras"));
                }
                boolean value = fixValues == null || fixValues.optBoolean(index, true);
                CheckBox box = checkbox(fixLabels.optString(index, "Fix " + (index + 1)), value);
                content.addView(box, matchWrap());
                optionsFixBoxes.add(box);
            }
            if (optionsPrototypeWorldIndex >= 0
                    && optionsPrototypeWorldIndex < optionsFixBoxes.size()) {
                optionsFixBoxes.get(optionsPrototypeWorldIndex)
                        .setOnCheckedChangeListener((button, checked) -> updatePelagiaRework());
            }
            updatePelagiaRework();
        }

        LinearLayout footer = new LinearLayout(this);
        footer.setOrientation(LinearLayout.HORIZONTAL);
        footer.setPadding(dp(16), dp(8), dp(16), dp(14));
        optionsCancelButton = button("Cancel", Color.rgb(43, 54, 70), view -> cancelOptions());
        optionsSaveButton = button("Save", Color.rgb(31, 122, 76), view -> saveOptions());
        optionsSaveButton.setTypeface(Typeface.DEFAULT_BOLD);
        LinearLayout.LayoutParams cancelParams = new LinearLayout.LayoutParams(
                0, dp(50), 1f);
        cancelParams.setMargins(dp(4), 0, dp(4), 0);
        LinearLayout.LayoutParams saveParams = new LinearLayout.LayoutParams(
                0, dp(50), 1f);
        saveParams.setMargins(dp(4), 0, dp(4), 0);
        footer.addView(optionsCancelButton, cancelParams);
        footer.addView(optionsSaveButton, saveParams);
        outer.addView(footer, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        setScreenView(outer);
    }

    private void updatePelagiaRework() {
        if (optionsFixBoxes == null
                || optionsPrototypeWorldIndex < 0
                || optionsPrototypeWorldIndex >= optionsFixBoxes.size()
                || optionsPelagiaReworkIndex < 0
                || optionsPelagiaReworkIndex >= optionsFixBoxes.size()) {
            return;
        }
        boolean gate = optionsFixBoxes.get(optionsPrototypeWorldIndex).isChecked();
        CheckBox rework = optionsFixBoxes.get(optionsPelagiaReworkIndex);
        rework.setEnabled(gate);
        if (!gate) {
            rework.setChecked(false);
        }
        rework.setTextColor(gate ? TEXT : MUTED);
    }

    private void cancelOptions() {
        if (optionsSaving) {
            return;
        }
        optionsLoaded = null;
        optionsSaving = false;
        showMainScreen(null);
    }

    private void saveOptions() {
        if (optionsSaving || optionsLoaded == null || optionsFixBoxes.isEmpty()) {
            return;
        }
        final int rendererPosition = clamp(optionsRenderer.getSelectedItemPosition(),
                0, RENDERER_VALUES.length - 1);
        final int tierPosition = clamp(optionsTier.getSelectedItemPosition(),
                0, TIER_LABELS.length - 1);
        final int scalingPosition = clamp(optionsScaling.getSelectedItemPosition(),
                0, SCALING_VALUES.length - 1);
        final int cameraPosition = clamp(optionsCamera.getSelectedItemPosition(),
                0, CAMERA_STYLES.length - 1);
        final int controllerPosition = clamp(optionsController.getSelectedItemPosition(),
                0, CONTROLLER_LAYOUT_VALUES.length - 1);
        final int hintsPosition = clamp(optionsHints.getSelectedItemPosition(),
                0, CONTROLLER_HINT_VALUES.length - 1);
        final boolean controls = optionsControls.isChecked();

        final JSONObject options = new JSONObject();
        try {
            options.put("renderer", RENDERER_VALUES[rendererPosition]);
            options.put("scaling", SCALING_VALUES[scalingPosition]);
            options.put("camera_style", cameraPosition);
            options.put("filtering", optionsFiltering);
            options.put("effects_volume", clamp(optionsEffects.getProgress(), 0, 15));
            options.put("music_volume", clamp(optionsMusic.getProgress(), 0, 15));
            options.put("controller_layout", CONTROLLER_LAYOUT_VALUES[controllerPosition]);
            options.put("controller_hints", CONTROLLER_HINT_VALUES[hintsPosition]);
            options.put("controls_hint", optionsControlsHint.isChecked());
            JSONArray fixes = new JSONArray();
            for (CheckBox box : optionsFixBoxes) {
                fixes.put(box.isChecked());
            }
            options.put("fixes", fixes);
        } catch (JSONException error) {
            showMessage("Could not save options", error.toString());
            return;
        }

        optionsSaving = true;
        final int token = ++operationToken;
        if (optionsSaveButton != null) {
            optionsSaveButton.setEnabled(false);
            optionsSaveButton.setText("Saving...");
        }
        if (optionsCancelButton != null) {
            optionsCancelButton.setEnabled(false);
        }
        worker.execute(() -> {
            String json = nativeSaveOptions(
                    dataRoot.getAbsolutePath(),
                    settingsFile.getAbsolutePath(),
                    options.toString());
            mainHandler.post(() -> {
                if (token != operationToken) {
                    return;
                }
                optionsSaving = false;
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                JSONObject result = parseJson(json);
                if (result != null && result.optBoolean("ok")) {
                    prefs.edit()
                            .putBoolean("on_screen_controls", controls)
                            .putInt("tier", tierPosition)
                            .apply();
                    Toast.makeText(this, "Options saved", Toast.LENGTH_SHORT).show();
                    showMainScreen(null);
                    return;
                }
                if (optionsSaveButton != null) {
                    optionsSaveButton.setEnabled(true);
                    optionsSaveButton.setText("Save");
                }
                if (optionsCancelButton != null) {
                    optionsCancelButton.setEnabled(true);
                }
                String error = result != null ? result.optString("error", "Unknown error")
                        : "The native launcher returned an unreadable save result";
                showMessage("Could not save options", error);
            });
        });
    }

    private JSONObject parseJson(String text) {
        if (text == null) {
            return null;
        }
        try {
            return new JSONObject(text);
        } catch (JSONException error) {
            Log.e(TAG, "Native launcher returned invalid JSON", error);
            return null;
        }
    }

    private void showMessage(String title, String message) {
        if (isFinishing() || isDestroyed()) {
            return;
        }
        new AlertDialog.Builder(this)
                .setTitle(title)
                .setMessage(message == null || message.isEmpty() ? "Unknown error" : message)
                .setPositiveButton("OK", null)
                .show();
    }

    private static int clamp(int value, int min, int max) {
        return Math.max(min, Math.min(max, value));
    }

    private static int indexOf(String[] values, String value, int fallback) {
        for (int index = 0; index < values.length; index++) {
            if (values[index].equals(value)) {
                return index;
            }
        }
        return fallback;
    }
}
