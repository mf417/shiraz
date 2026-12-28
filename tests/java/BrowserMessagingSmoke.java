// SPDX-License-Identifier: GPL-3.0-only
package android.view;

import android.content.ContentUris;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.content.res.Configuration;
import android.graphics.Bitmap;
import android.graphics.BitmapShader;
import android.graphics.Canvas;
import android.graphics.ColorSpace;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Shader;
import android.graphics.Picture;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.LayerDrawable;
import android.net.Uri;
import android.os.Parcel;
import android.text.Html;
import android.text.util.Linkify;
import android.util.Patterns;

/** Framework regressions for API references found in Fenix and Matrix clients. */
public class BrowserMessagingSmoke {
    private static void check(boolean value, String message) {
        if (!value) throw new AssertionError(message);
    }

    private static void configuration() {
        Configuration base = new Configuration();
        base.colorMode = Configuration.COLOR_MODE_HDR_YES | Configuration.COLOR_MODE_WIDE_COLOR_GAMUT_NO;
        base.fontWeightAdjustment = 300;
        Configuration delta = new Configuration();
        delta.colorMode = Configuration.COLOR_MODE_WIDE_COLOR_GAMUT_YES;
        delta.fontWeightAdjustment = 0;
        int mask = ActivityInfo.CONFIG_COLOR_MODE | ActivityInfo.CONFIG_FONT_WEIGHT_ADJUSTMENT;
        check(base.diff(delta) == mask && !base.isScreenWideColorGamut(), "nonmutating diff");
        check(base.updateFrom(delta) == mask && base.isScreenHdr() && base.isScreenWideColorGamut(),
                "preserve HDR on gamut change");
        check(base.fontWeightAdjustment == 0 && base.diff(new Configuration()) == 0, "weight reset");
        Parcel parcel = Parcel.obtain();
        base.writeToParcel(parcel, 0);
        parcel.setDataPosition(0);
        Configuration copy = Configuration.CREATOR.createFromParcel(parcel);
        check(base.equals(copy) && base.hashCode() == copy.hashCode(), "configuration parcel");
        parcel.recycle();
    }

    private static void layers() {
        LayerDrawable layers = new LayerDrawable(new Drawable[0]);
        layers.setBounds(0, 0, 100, 100);
        ColorDrawable first = new ColorDrawable();
        int i = layers.addLayer(first);
        layers.setId(i, 42);
        layers.setLayerInsetLeft(i, 3);
        layers.setLayerInsetRight(i, 4);
        layers.setLayerInsetTop(i, 5);
        layers.setLayerInsetBottom(i, 6);
        layers.setLayerInsetStart(i, 7);
        check(first.getBounds().equals(new Rect(7, 5, 96, 94)), "start overrides left");
        layers.setLayoutDirection(1);
        check(first.getBounds().equals(new Rect(3, 5, 93, 94)), "RTL fallback");
        layers.setLayerInsetEnd(i, 9);
        layers.setLayerWidth(i, 20);
        layers.setLayerHeight(i, 30);
        ColorDrawable second = new ColorDrawable();
        check(layers.setDrawableByLayerId(42, second) && first.getCallback() == null, "detach");
        check(second.getCallback() == layers && second.getBounds().equals(new Rect(9, 5, 29, 35)),
                "replacement geometry");
        check(!layers.setDrawableByLayerId(43, first), "unknown layer");
    }

    private static void links() {
        check(Patterns.WEB_URL.matcher("https://matrix.org:443/a?b=c#room").matches(), "URL");
        check(Patterns.WEB_URL.matcher("例子.测试").matches(), "international domain");
        check(!Patterns.WEB_URL.matcher("not a domain").matches(), "invalid domain");
        check(Patterns.PHONE.matcher("+1 (202) 555-0123").matches(), "phone");
        check(!Linkify.sUrlMatchFilter.acceptMatch("a@matrix.org", 2, 12), "email domain");
        check("&lt;&amp;&gt;&nbsp; &#128640;".equals(Html.escapeHtml("<&>  🚀")), "HTML");
        Uri uri = ContentUris.withAppendedId(Uri.parse("content://media/images?q=1#f"), 42);
        check("content://media/images/42?q=1#f".equals(uri.toString()), "URI suffix");
        Intent intent = new Intent().putExtra("attachments", new Uri[]{uri});
        check(intent.getParcelableArrayExtra("attachments", Uri.class)[0].equals(uri), "typed URI");
    }

    private static void colors() {
        ColorSpace lab = ColorSpace.get(ColorSpace.Named.OK_LAB);
        ColorSpace rgb = ColorSpace.get(ColorSpace.Named.SRGB);
        float[] red = ColorSpace.connect(rgb, lab).transform(1f, 0f, 0f);
        check(Math.abs(red[0] - 0.628f) < 0.002 && Math.abs(red[1] - 0.225f) < 0.002
                && Math.abs(red[2] - 0.126f) < 0.002, "Oklab reference red");
        float[] back = ColorSpace.connect(lab, rgb).transform(red);
        check(back[0] > 0.999f && back[1] < 0.001f && back[2] < 0.001f, "Oklab round trip");

        Bitmap dest = Bitmap.createBitmap(6, 2, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(dest);
        Paint paint = new Paint();
        paint.setShader(new LinearGradient(2, 0, 4, 0, 0xffffffff, 0xff000000, Shader.TileMode.DECAL));
        canvas.drawRect(0, 0, 6, 2, paint);
        check(dest.getPixel(0, 0) == 0 && dest.getPixel(5, 0) == 0
                && dest.getPixel(2, 0) >>> 24 == 255, "decal gradient");
        dest.eraseColor(0);
        Bitmap tile = Bitmap.createBitmap(1, 1, Bitmap.Config.ARGB_8888);
        tile.eraseColor(0xffff0000);
        paint.setShader(new BitmapShader(tile, Shader.TileMode.DECAL, Shader.TileMode.REPEAT));
        canvas.drawRect(0, 0, 6, 2, paint);
        check(dest.getPixel(0, 1) == 0xffff0000 && dest.getPixel(1, 1) == 0, "decal bitmap");
    }

    private static void surfaces() {
        Surface owner = new Surface();
        owner.shirazConfigure(8, 8, PixelFormat.RGBA_8888);
        SurfaceControl control = SurfaceControl.forView(owner, 8, 8, PixelFormat.RGBA_8888);
        Surface handle = new Surface(control);
        handle.setFrameRate(24, Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE);
        try {
            handle.setFrameRate(Float.NaN, 0);
            throw new AssertionError("invalid fps");
        } catch (IllegalArgumentException expected) { }
        long before = owner.shirazFrameNumber();
        Canvas canvas = handle.lockCanvas(null);
        canvas.drawColor(0xff00ff00);
        handle.unlockCanvasAndPost(canvas);
        check(owner.shirazFrameNumber() > before, "shared queue");
        owner.shirazConfigure(16, 8, PixelFormat.RGBA_8888);
        check(handle.shirazWidth() == 16 && handle.shirazHeight() == 8, "resized producer");
        handle.release();
        check(!handle.isValid() && owner.isValid(), "independent release");
        Surface another = new Surface(control);
        owner.release();
        check(!another.isValid() && !control.isValid(), "owner destruction");
        another.release();
        control.release();
    }

    public static void main(String[] args) {
        configuration();
        layers();
        links();
        Bitmap source = Bitmap.createBitmap(2, 2, Bitmap.Config.ARGB_8888);
        Bitmap snapshot = source.asShared();
        source.eraseColor(0xffff0000);
        check(!snapshot.isMutable() && snapshot.getPixel(0, 0) == 0, "immutable snapshot");
        Picture picture = new Picture();
        picture.beginRecording(3, 4).drawColor(0xff0000ff);
        Bitmap recorded = Bitmap.createBitmap(picture);
        check(!recorded.isMutable() && recorded.getPixel(1, 2) == 0xff0000ff, "picture replay");
        colors();
        surfaces();
        System.out.println("BROWSER_MESSAGING_OK");
    }
}
