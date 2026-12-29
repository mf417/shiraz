// SPDX-License-Identifier: GPL-3.0-only
import android.graphics.*;

public class BlurRenderingSmoke {
    private static void edge(Shader.TileMode mode, int first, int last) {
        RenderNode node = new RenderNode("edge");
        node.setPosition(0, 0, 3, 1);
        node.setRenderEffect(RenderEffect.createBlurEffect(1, 0, mode));
        RecordingCanvas rec = node.beginRecording();
        Paint red = new Paint();
        red.setColor(0xffff0000);
        rec.drawRect(0, 0, 1, 1, red);
        node.endRecording();
        Bitmap target = Bitmap.createBitmap(3, 1, Bitmap.Config.ARGB_8888);
        new Canvas(target).drawRenderNode(node);
        int[] alpha = {first, 85, last};
        for (int x = 0; x < 3; x++) {
            int expected = alpha[x] == 0 ? 0 : (alpha[x] << 24) | 0xff0000;
            int pixel = target.getPixel(x, 0);
            if (pixel != expected)
                throw new AssertionError(mode + " at " + x + " got " + Integer.toHexString(pixel));
        }
    }

    private static void wideBlur() {
        int[] source = {0x0000ff00, 0xffff0000, 0x000000ff};
        int[] result = new int[3];
        // 321 samples span 107 copies of this line, including transparent pixels.
        shiraz.runtime.NativeBitmap.boxBlur(source, result, 1, 3, 160, 160,
                Shader.TileMode.REPEAT.ordinal());
        for (int color : result) {
            if (color != 0x55ff0000) throw new AssertionError("Wide blur leaked hidden RGB");
        }
        if (source[1] != 0xffff0000) throw new AssertionError("Blur modified the source");
        try {
            shiraz.runtime.NativeBitmap.boxBlur(source, result, 2, 2, 1, 1, 0);
            throw new AssertionError("Accepted short pixel buffers");
        } catch (IllegalArgumentException expected) {
            // Reject invalid array sizes before accessing pixel data.
        }
    }

    private static void emptyLayer() {
        Bitmap target = Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888);
        target.eraseColor(Color.BLUE);
        Canvas canvas = new Canvas(target);
        RenderNode node = new RenderNode("empty");
        node.setPosition(0, 0, 4, 4);
        node.beginRecording();
        node.endRecording();
        node.setRenderEffect(RenderEffect.createBlurEffect(160, 160, Shader.TileMode.CLAMP));
        int generation = target.getGenerationId();
        canvas.drawRenderNode(node);
        if (target.getGenerationId() != generation) throw new AssertionError("Redrew empty layer");
        Bitmap input = Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888);
        input.eraseColor(Color.RED);
        node.setRenderEffect(RenderEffect.createBlurEffect(160, 160,
                RenderEffect.createBitmapEffect(input), Shader.TileMode.CLAMP));
        canvas.drawRenderNode(node);
        if (target.getPixel(2, 2) != Color.RED) throw new AssertionError("Skipped bitmap input");
    }

    private static void shadow() {
        Bitmap target = Bitmap.createBitmap(100, 100, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(target);
        Paint paint = new Paint();
        paint.setColor(0x801b1d22);
        paint.setMaskFilter(new BlurMaskFilter(12, BlurMaskFilter.Blur.NORMAL));
        Path tile = new Path();
        tile.addRoundRect(new RectF(24, 24, 76, 76), 12, 12, Path.Direction.CW);
        canvas.save();
        canvas.clipOutPath(tile);
        canvas.drawRect(24, 28, 76, 72, paint);
        canvas.restore();
        int near = target.getPixel(23, 50);
        int far = target.getPixel(16, 50);
        if (target.getPixel(50, 50) != 0 || target.getPixel(0, 0) != 0
                || (near & 0xffffff) != 0x1b1d22 || (near >>> 24) >= 128
                || (near >>> 24) <= (far >>> 24) || (far >>> 24) == 0)
            throw new AssertionError("Expected a soft tinted shadow outside the cutout");
    }

    public static void main(String[] args) {
        edge(Shader.TileMode.CLAMP, 170, 0);
        edge(Shader.TileMode.REPEAT, 85, 85);
        edge(Shader.TileMode.MIRROR, 170, 0);
        edge(Shader.TileMode.DECAL, 85, 0);
        emptyLayer();
        wideBlur();
        shadow();
        System.out.println("BLUR_RENDERING_OK");
    }
}
