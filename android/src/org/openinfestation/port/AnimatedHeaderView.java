package org.openinfestation.port;

import android.content.Context;
import android.content.res.AssetManager;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.Typeface;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.View;

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;

/** The pre-game launcher's animated header: the tracked retail-style
 * flipbook (624 x 98 frames, 192 frames in 16 columns, 20 ms each), decoded
 * from the APK assets and drawn straight from the atlas. */
public class AnimatedHeaderView extends View {
    private static final String TAG = "Infestation";
    private static final String MANIFEST_ASSET = "header-animation.json";
    private static final String ATLAS_ASSET = "infestation-header-animation.png";

    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Paint bitmapPaint = new Paint(Paint.FILTER_BITMAP_FLAG | Paint.DITHER_FLAG);
    private final Paint blackPaint = new Paint();
    private final Paint borderPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint fallbackTextPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Rect sourceRect = new Rect();
    private final Rect destinationRect = new Rect();

    private Bitmap atlas;
    private int frameWidth;
    private int frameHeight;
    private int frameCount;
    private int columns;
    private long frameMicros;
    private long loopMicros;
    private long animationStartNanos;
    private int shownFrame = -1;
    private boolean attached;

    private final Runnable tick = new Runnable() {
        @Override
        public void run() {
            if (!attached || atlas == null) {
                return;
            }
            long elapsedMicros = (System.nanoTime() - animationStartNanos) / 1000L;
            long phaseMicros = elapsedMicros % loopMicros;
            if (phaseMicros < 0L) {
                phaseMicros += loopMicros;
            }
            int frame = (int) (phaseMicros / frameMicros);
            if (frame != shownFrame) {
                shownFrame = frame;
                invalidate();
            }
            long nextMicros = frameMicros * ((long) frame + 1L) - phaseMicros;
            if (nextMicros <= 0L) {
                nextMicros = frameMicros;
            }
            long delayMs = Math.max(4L, (nextMicros + 999L) / 1000L);
            handler.postDelayed(this, delayMs);
        }
    };

    public AnimatedHeaderView(Context context) {
        super(context);
        blackPaint.setColor(Color.BLACK);
        borderPaint.setColor(Color.rgb(47, 58, 74));
        borderPaint.setStyle(Paint.Style.STROKE);
        borderPaint.setStrokeWidth(Math.max(1f, context.getResources().getDisplayMetrics().density));
        fallbackTextPaint.setColor(Color.rgb(236, 239, 242));
        fallbackTextPaint.setTypeface(Typeface.DEFAULT_BOLD);
        fallbackTextPaint.setTextAlign(Paint.Align.CENTER);
        setContentDescription("OpenInfestation");
        loadAsync();
    }

    private void loadAsync() {
        final Context app = getContext().getApplicationContext();
        Thread loader = new Thread(() -> {
            final Loaded loaded = decode(app.getAssets());
            post(() -> applyLoaded(loaded));
        }, "header-animation-load");
        loader.setDaemon(true);
        loader.start();
    }

    private void applyLoaded(Loaded loaded) {
        if (loaded == null || loaded.bitmap == null) {
            invalidate();
            return;
        }
        atlas = loaded.bitmap;
        frameWidth = loaded.frameWidth;
        frameHeight = loaded.frameHeight;
        frameCount = loaded.frameCount;
        columns = loaded.columns;
        frameMicros = loaded.frameMicros;
        loopMicros = loaded.loopMicros;
        fallbackTextPaint.setTypeface(Typeface.DEFAULT_BOLD);
        if (attached) {
            startTicking();
        } else {
            invalidate();
        }
    }

    private static Loaded decode(AssetManager assets) {
        try {
            String manifestText;
            try (InputStream input = assets.open(MANIFEST_ASSET)) {
                manifestText = readUtf8(input);
            }
            JSONObject manifest = new JSONObject(manifestText);
            int frameWidth = manifest.getInt("frame_width");
            int frameHeight = manifest.getInt("frame_height");
            int frameCount = manifest.getInt("frame_count");
            int columns = manifest.getInt("columns");
            long frameMicros = manifest.getLong("frame_micros");
            if (frameWidth <= 0 || frameHeight <= 0 || frameCount <= 0 || columns <= 0
                    || frameMicros <= 0) {
                throw new IllegalArgumentException("invalid header animation manifest");
            }
            long rowsLong = ((long) frameCount + columns - 1) / columns;
            long widthLong = (long) frameWidth * columns;
            long heightLong = (long) frameHeight * rowsLong;
            if (rowsLong > Integer.MAX_VALUE || widthLong > Integer.MAX_VALUE
                    || heightLong > Integer.MAX_VALUE) {
                throw new IllegalArgumentException("header animation atlas is too large");
            }
            int atlasWidth = (int) widthLong;
            int atlasHeight = (int) heightLong;
            long loopMicros = frameMicros * frameCount;

            BitmapFactory.Options options = new BitmapFactory.Options();
            options.inScaled = false;
            options.inPreferredConfig = Bitmap.Config.RGB_565;
            Bitmap atlas;
            try (InputStream input = assets.open(ATLAS_ASSET)) {
                atlas = BitmapFactory.decodeStream(input, null, options);
            }
            if (atlas == null) {
                throw new IOException("cannot decode " + ATLAS_ASSET);
            }
            if (atlas.getWidth() != atlasWidth || atlas.getHeight() != atlasHeight) {
                int width = atlas.getWidth();
                int height = atlas.getHeight();
                atlas.recycle();
                throw new IOException("atlas is " + width + "x" + height + ", expected "
                        + atlasWidth + "x" + atlasHeight);
            }
            Log.i(TAG, "Loaded header animation: " + frameCount + " frames, "
                    + atlasWidth + "x" + atlasHeight + " " + atlas.getConfig());
            return new Loaded(atlas, frameWidth, frameHeight, frameCount, columns,
                    frameMicros, loopMicros);
        } catch (Exception error) {
            Log.e(TAG, "Cannot load the header animation; using a text banner", error);
            return null;
        }
    }

    private static String readUtf8(InputStream input) throws IOException {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        byte[] buffer = new byte[4096];
        int read;
        while ((read = input.read(buffer)) != -1) {
            bytes.write(buffer, 0, read);
        }
        return new String(bytes.toByteArray(), StandardCharsets.UTF_8);
    }

    private void startTicking() {
        handler.removeCallbacks(tick);
        animationStartNanos = System.nanoTime();
        shownFrame = -1;
        tick.run();
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        attached = true;
        if (atlas != null) {
            startTicking();
        }
    }

    @Override
    protected void onDetachedFromWindow() {
        attached = false;
        handler.removeCallbacks(tick);
        super.onDetachedFromWindow();
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        int widthMode = MeasureSpec.getMode(widthMeasureSpec);
        int widthSize = MeasureSpec.getSize(widthMeasureSpec);
        int width = widthMode == MeasureSpec.UNSPECIFIED
                ? getResources().getDisplayMetrics().widthPixels
                : widthSize;
        float aspect = frameWidth > 0 && frameHeight > 0
                ? (float) frameHeight / (float) frameWidth
                : 98f / 624f;
        int minHeight = dp(64);
        int maxHeight = Math.max(minHeight,
                Math.round(getResources().getDisplayMetrics().heightPixels * 0.17f));
        int desiredHeight = Math.max(minHeight, Math.min(maxHeight, Math.round(width * aspect)));
        int measuredWidth = resolveSize(width, widthMeasureSpec);
        int measuredHeight = resolveSize(desiredHeight, heightMeasureSpec);
        setMeasuredDimension(measuredWidth, measuredHeight);
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    @Override
    protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        int width = getWidth();
        int height = getHeight();
        canvas.drawRect(0, 0, width, height, blackPaint);
        if (atlas == null || frameWidth <= 0 || frameHeight <= 0 || loopMicros <= 0) {
            drawFallback(canvas, width, height);
            return;
        }
        int frame = Math.max(0, Math.min(frameCount - 1, shownFrame));
        int row = frame / columns;
        int column = frame % columns;
        sourceRect.set(
                column * frameWidth,
                row * frameHeight,
                (column + 1) * frameWidth,
                (row + 1) * frameHeight);
        float frameAspect = (float) frameWidth / (float) frameHeight;
        int drawHeight = height;
        int drawWidth = Math.round(height * frameAspect);
        if (drawWidth > width) {
            drawWidth = width;
            drawHeight = Math.round(width / frameAspect);
        }
        int left = (width - drawWidth) / 2;
        int top = (height - drawHeight) / 2;
        destinationRect.set(left, top, left + drawWidth, top + drawHeight);
        canvas.drawBitmap(atlas, sourceRect, destinationRect, bitmapPaint);
        canvas.drawRect(destinationRect, borderPaint);
    }

    private void drawFallback(Canvas canvas, int width, int height) {
        float textSize = Math.max(dp(18), height * 0.42f);
        fallbackTextPaint.setTextSize(textSize);
        Paint.FontMetrics metrics = fallbackTextPaint.getFontMetrics();
        float baseline = height / 2f - (metrics.ascent + metrics.descent) / 2f;
        canvas.drawText("INFESTATION", width / 2f, baseline, fallbackTextPaint);
    }

    private static final class Loaded {
        final Bitmap bitmap;
        final int frameWidth;
        final int frameHeight;
        final int frameCount;
        final int columns;
        final long frameMicros;
        final long loopMicros;

        Loaded(Bitmap bitmap, int frameWidth, int frameHeight, int frameCount, int columns,
                long frameMicros, long loopMicros) {
            this.bitmap = bitmap;
            this.frameWidth = frameWidth;
            this.frameHeight = frameHeight;
            this.frameCount = frameCount;
            this.columns = columns;
            this.frameMicros = frameMicros;
            this.loopMicros = loopMicros;
        }
    }
}
