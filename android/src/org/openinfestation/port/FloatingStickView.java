package org.openinfestation.port;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Path;
import android.view.MotionEvent;
import android.view.View;

/**
 * Draws the floating gameplay move stick above RetroTouch: a larger thumb
 * with RetroTouch's held-move-stick fill, border and colours, and four faint
 * directional arrows marking the hidden drag limit around its origin. The
 * arrow toward the direction pushed brightens; no range ring is drawn.
 */
final class FloatingStickView extends View {
    /** The thumb's radius as a fraction of the old move stick's base radius. */
    static final float KNOB_RADIUS_FRACTION = 0.52f;
    private static final float BORDER_WIDTH_FRACTION = 0.055f;
    private static final int FILL_COLOR = Color.rgb(88, 150, 195);
    private static final int BORDER_COLOR = Color.rgb(170, 215, 250);
    private static final float OPACITY = 0.45f;
    /** Direction markers: outward triangles at the hidden limit, scaled to the thumb. */
    private static final float ARROW_LENGTH_FRACTION = 0.56f;
    private static final float ARROW_HALF_WIDTH_RATIO = 0.54f;
    private static final float ARROW_OPACITY = 0.32f;
    private static final float ARROW_ACTIVE_OPACITY = 0.85f;
    private static final float ARROW_ACTIVE_THRESHOLD = 0.15f;

    private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint border = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint arrowPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path arrowPath = new Path();
    private boolean shown;
    private float originX;
    private float originY;
    private float x;
    private float y;
    private float radius;
    private float rangeRadius;
    private float normalizedX;
    private float normalizedY;
    private float borderWidth;

    FloatingStickView(Context context) {
        super(context);
        setWillNotDraw(false);
        setClickable(false);
        setFocusable(false);
        fill.setStyle(Paint.Style.FILL);
        border.setStyle(Paint.Style.STROKE);
        border.setStrokeCap(Paint.Cap.ROUND);
        border.setStrokeJoin(Paint.Join.ROUND);
        arrowPaint.setStyle(Paint.Style.FILL);
    }

    void show(float originX, float originY, float radius, float rangeRadius) {
        this.originX = originX;
        this.originY = originY;
        this.x = originX;
        this.y = originY;
        this.radius = radius;
        this.rangeRadius = Math.max(1.0f, rangeRadius);
        this.normalizedX = 0.0f;
        this.normalizedY = 0.0f;
        this.borderWidth = BORDER_WIDTH_FRACTION * radius * 2.0f;
        shown = true;
        invalidate();
    }

    void moveTo(float x, float y, float normalizedX, float normalizedY) {
        if (!shown) {
            return;
        }
        this.x = x;
        this.y = y;
        this.normalizedX = normalizedX;
        this.normalizedY = normalizedY;
        invalidate();
    }

    void hide() {
        if (!shown) {
            return;
        }
        shown = false;
        invalidate();
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        return false;
    }

    @Override
    protected void onDraw(Canvas canvas) {
        if (!shown) {
            return;
        }
        float arrowLength = Math.min(radius * ARROW_LENGTH_FRACTION, rangeRadius * 0.5f);
        float arrowHalfWidth = arrowLength * ARROW_HALF_WIDTH_RATIO;
        boolean up = normalizedY < -ARROW_ACTIVE_THRESHOLD;
        boolean down = normalizedY > ARROW_ACTIVE_THRESHOLD;
        boolean left = normalizedX < -ARROW_ACTIVE_THRESHOLD;
        boolean right = normalizedX > ARROW_ACTIVE_THRESHOLD;
        drawArrow(canvas, 0.0f, -1.0f, arrowLength, arrowHalfWidth, up);
        drawArrow(canvas, 0.0f, 1.0f, arrowLength, arrowHalfWidth, down);
        drawArrow(canvas, -1.0f, 0.0f, arrowLength, arrowHalfWidth, left);
        drawArrow(canvas, 1.0f, 0.0f, arrowLength, arrowHalfWidth, right);

        int alpha = Math.round(255.0f * OPACITY);
        fill.setColor(withAlpha(FILL_COLOR, alpha));
        border.setStrokeWidth(borderWidth);
        border.setColor(withAlpha(BORDER_COLOR, alpha));
        canvas.drawCircle(x, y, radius, fill);
        canvas.drawCircle(x, y, Math.max(0.0f, radius - borderWidth * 0.5f), border);
    }

    private void drawArrow(Canvas canvas, float dirX, float dirY, float length,
                            float halfWidth, boolean active) {
        float tipX = originX + dirX * rangeRadius;
        float tipY = originY + dirY * rangeRadius;
        float baseDistance = rangeRadius - length;
        float baseX = originX + dirX * baseDistance;
        float baseY = originY + dirY * baseDistance;
        float perpX = -dirY * halfWidth;
        float perpY = dirX * halfWidth;
        arrowPath.reset();
        arrowPath.moveTo(tipX, tipY);
        arrowPath.lineTo(baseX + perpX, baseY + perpY);
        arrowPath.lineTo(baseX - perpX, baseY - perpY);
        arrowPath.close();
        float opacity = active ? ARROW_ACTIVE_OPACITY : ARROW_OPACITY;
        arrowPaint.setColor(withAlpha(BORDER_COLOR, Math.round(255.0f * opacity)));
        canvas.drawPath(arrowPath, arrowPaint);
    }

    private static int withAlpha(int color, int alpha) {
        return (color & 0x00FFFFFF) | (Math.max(0, Math.min(255, alpha)) << 24);
    }
}
