// SPDX-License-Identifier: GPL-3.0-only
//! Exercise actual Android animation resources on standalone ART. No external
//! app, display, sleeps or real-time scheduling is involved.
use std::path::Path;

pub(super) fn inputs(root: &Path, work: &Path) {
    super::resource_apk(
        root,
        work,
        "motion.apk",
        &[
            (
                "AndroidManifest.xml",
                r#"<manifest package="test.motion"/>"#,
            ),
            (
                "res/values/styles.xml",
                r#"<resources>
            <attr name="pulseDuration" format="integer"/>
            <style name="Short"><item name="pulseDuration">123</item></style>
            <style name="Long"><item name="pulseDuration">456</item></style>
        </resources>"#,
            ),
            (
                "res/animator/pulse.xml",
                r#"<objectAnimator xmlns:android="http://schemas.android.com/apk/res/android"
            android:propertyName="alpha" android:duration="?attr/pulseDuration"
            android:valueFrom="0.0" android:valueTo="1.0"/>"#,
            ),
            (
                "res/anim/enter.xml",
                r#"<set xmlns:android="http://schemas.android.com/apk/res/android">
            <translate android:duration="150" android:fromXDelta="100%p" android:toXDelta="0"/>
        </set>"#,
            ),
            (
                "res/anim/leave.xml",
                r#"<set xmlns:android="http://schemas.android.com/apk/res/android">
            <translate android:duration="150" android:fromXDelta="0" android:toXDelta="100%p"/>
        </set>"#,
            ),
            (
                "res/anim/recede.xml",
                r#"<set xmlns:android="http://schemas.android.com/apk/res/android">
            <scale android:duration="150" android:pivotX="50%" android:pivotY="50%"
                android:fromXScale="1" android:fromYScale="1" android:toXScale="0.85" android:toYScale="0.85"/>
            <alpha android:duration="150" android:fromAlpha="1" android:toAlpha="0.6"/>
        </set>"#,
            ),
            (
                "res/anim/restore.xml",
                r#"<set xmlns:android="http://schemas.android.com/apk/res/android">
            <alpha android:duration="150" android:fromAlpha="0.6" android:toAlpha="1"/>
            <scale android:duration="150" android:pivotX="50%" android:pivotY="50%"
                android:fromXScale="0.85" android:fromYScale="0.85" android:toXScale="1" android:toYScale="1"/>
        </set>"#,
            ),
        ],
    );
}

pub(super) const PROBE: &str = r#".class public final Lshiraz/runtime/MotionChecks;
.super Landroid/content/ContextWrapper;

.field private final resources:Landroid/content/res/Resources;
.field private final theme:Landroid/content/res/Resources$Theme;

.method public constructor <init>()V
.locals 2
const/4 v0, 0x0
invoke-direct {p0, v0}, Landroid/content/ContextWrapper;-><init>(Landroid/content/Context;)V
const-string v0, "motion/motion.apk"
const/16 v1, 0x80
invoke-static {v0, v1, v1}, Landroid/content/res/Resources;->shirazOpen(Ljava/lang/String;II)Landroid/content/res/Resources;
move-result-object v0
iput-object v0, p0, Lshiraz/runtime/MotionChecks;->resources:Landroid/content/res/Resources;
invoke-virtual {v0}, Landroid/content/res/Resources;->newTheme()Landroid/content/res/Resources$Theme;
move-result-object v0
iput-object v0, p0, Lshiraz/runtime/MotionChecks;->theme:Landroid/content/res/Resources$Theme;
return-void
.end method

.method public getApplicationInfo()Landroid/content/pm/ApplicationInfo;
.locals 2
new-instance v0, Landroid/content/pm/ApplicationInfo;
invoke-direct {v0}, Landroid/content/pm/ApplicationInfo;-><init>()V
sget v1, Landroid/os/Build$VERSION;->SDK_INT:I
iput v1, v0, Landroid/content/pm/ApplicationInfo;->targetSdkVersion:I
return-object v0
.end method

.method public getResources()Landroid/content/res/Resources;
.locals 1
iget-object v0, p0, Lshiraz/runtime/MotionChecks;->resources:Landroid/content/res/Resources;
return-object v0
.end method

.method public getTheme()Landroid/content/res/Resources$Theme;
.locals 1
iget-object v0, p0, Lshiraz/runtime/MotionChecks;->theme:Landroid/content/res/Resources$Theme;
return-object v0
.end method

.method private animation(Ljava/lang/String;)I
.locals 3
iget-object v0, p0, Lshiraz/runtime/MotionChecks;->resources:Landroid/content/res/Resources;
const-string v1, "anim"
const-string v2, "test.motion"
invoke-virtual {v0, p1, v1, v2}, Landroid/content/res/Resources;->getIdentifier(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I
move-result v0
if-eqz v0, :fail
return v0
:fail
new-instance v0, Ljava/lang/AssertionError;
invoke-direct {v0}, Ljava/lang/AssertionError;-><init>()V
throw v0
.end method

.method public static run()V
.locals 3
new-instance v0, Lshiraz/runtime/MotionChecks;
invoke-direct {v0}, Lshiraz/runtime/MotionChecks;-><init>()V
const/4 v1, 0x0
invoke-direct {v0, v1}, Lshiraz/runtime/MotionChecks;->page(Z)V
const/4 v1, 0x1
invoke-direct {v0, v1}, Lshiraz/runtime/MotionChecks;->page(Z)V
invoke-direct {v0}, Lshiraz/runtime/MotionChecks;->curves()V
invoke-direct {v0}, Lshiraz/runtime/MotionChecks;->panels()V
invoke-direct {v0}, Lshiraz/runtime/MotionChecks;->vectors()V
iget-object v1, v0, Lshiraz/runtime/MotionChecks;->resources:Landroid/content/res/Resources;
invoke-virtual {v1}, Landroid/content/res/Resources;->shirazClose()V
return-void
.end method

# Each vector target needs its own animator, including the first one.
# Applying another style must resolve the new duration.
.method private vectors()V
.locals 10
iget-object v0, p0, Lshiraz/runtime/MotionChecks;->resources:Landroid/content/res/Resources;
iget-object v1, p0, Lshiraz/runtime/MotionChecks;->theme:Landroid/content/res/Resources$Theme;
const-string v2, "test.motion"
const-string v3, "animator"
const-string v4, "pulse"
invoke-virtual {v0, v4, v3, v2}, Landroid/content/res/Resources;->getIdentifier(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I
move-result v3
const-string v4, "style"
const-string v5, "Short"
invoke-virtual {v0, v5, v4, v2}, Landroid/content/res/Resources;->getIdentifier(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I
move-result v5
const-string v6, "Long"
invoke-virtual {v0, v6, v4, v2}, Landroid/content/res/Resources;->getIdentifier(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I
move-result v6
const/4 v2, 0x1
invoke-virtual {v1, v5, v2}, Landroid/content/res/Resources$Theme;->applyStyle(IZ)V
monitor-enter v0
:try_start
invoke-static {p0, v3}, Landroid/content/res/Resources;->shirazVectorTarget(Landroid/content/Context;I)Landroid/animation/Animator;
move-result-object v4
const-wide/16 v7, 0x2a
invoke-virtual {v4, v7, v8}, Landroid/animation/Animator;->setDuration(J)Landroid/animation/Animator;
invoke-static {p0, v3}, Landroid/content/res/Resources;->shirazVectorTarget(Landroid/content/Context;I)Landroid/animation/Animator;
move-result-object v5
invoke-virtual {v1, v6, v2}, Landroid/content/res/Resources$Theme;->applyStyle(IZ)V
invoke-static {p0, v3}, Landroid/content/res/Resources;->shirazVectorTarget(Landroid/content/Context;I)Landroid/animation/Animator;
move-result-object v6
:try_end
monitor-exit v0
if-eq v4, v5, :fail
invoke-virtual {v5}, Landroid/animation/Animator;->getDuration()J
move-result-wide v7
const-wide/16 v1, 0x7b
cmp-long v9, v7, v1
if-nez v9, :fail
invoke-virtual {v6}, Landroid/animation/Animator;->getDuration()J
move-result-wide v7
const-wide/16 v1, 0x1c8
cmp-long v9, v7, v1
if-nez v9, :fail
return-void
:release
move-exception v1
monitor-exit v0
throw v1
.catchall {:try_start .. :try_end} :release
:fail
new-instance v0, Ljava/lang/AssertionError;
invoke-direct {v0}, Ljava/lang/AssertionError;-><init>()V
throw v0
.end method

# Both requests are Intent launches. For a clear-top return the outgoing
# slide must stay above the restoring page even though back is false.
.method private page(Z)V
.locals 12
new-instance v0, Lshiraz/runtime/ActivityTransition;
invoke-direct {v0}, Lshiraz/runtime/ActivityTransition;-><init>()V
const/16 v6, 0x80
sget-object v7, Landroid/graphics/Bitmap$Config;->ARGB_8888:Landroid/graphics/Bitmap$Config;
invoke-static {v6, v6, v7}, Landroid/graphics/Bitmap;->createBitmap(IILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;
move-result-object v1
move-object v2, p0
const/4 v4, 0x0
const/4 v5, 0x0
const/4 v6, 0x2
new-array v3, v6, [I
const v8, 0xff336699
const v9, 0xffdd6600
if-nez p1, :returning
const-string v6, "enter"
const-string v7, "recede"
goto :start
:returning
const-string v6, "restore"
const-string v7, "leave"
move v10, v8
move v8, v9
move v9, v10
:start
invoke-direct {p0, v6}, Lshiraz/runtime/MotionChecks;->animation(Ljava/lang/String;)I
move-result v6
aput v6, v3, v4
invoke-direct {p0, v7}, Lshiraz/runtime/MotionChecks;->animation(Ljava/lang/String;)I
move-result v7
const/4 v6, 0x1
aput v7, v3, v6
invoke-virtual {v1, v8}, Landroid/graphics/Bitmap;->eraseColor(I)V
invoke-virtual/range {v0 .. v5}, Lshiraz/runtime/ActivityTransition;->start(Landroid/graphics/Bitmap;Landroid/content/Context;[IZZ)V
invoke-virtual {v1, v9}, Landroid/graphics/Bitmap;->eraseColor(I)V
const-wide/16 v6, 0x64
invoke-virtual {v0, v1, v6, v7}, Lshiraz/runtime/ActivityTransition;->compose(Landroid/graphics/Bitmap;J)Z
move-result v10
if-eqz v10, :fail
const-wide/16 v6, 0xaf
invoke-virtual {v0, v1, v6, v7}, Lshiraz/runtime/ActivityTransition;->composeCached(Landroid/graphics/Bitmap;J)Z
move-result v10
if-eqz v10, :fail
invoke-virtual {v1, v4, v4}, Landroid/graphics/Bitmap;->getPixel(II)I
move-result v10
const v11, 0xff000000
if-eq v10, v11, :fail
const/16 v6, 0x7f
invoke-virtual {v1, v6, v6}, Landroid/graphics/Bitmap;->getPixel(II)I
move-result v10
const v11, 0xffdd6600
if-ne v10, v11, :fail
const-wide/16 v6, 0x100
invoke-virtual {v0, v1, v6, v7}, Lshiraz/runtime/ActivityTransition;->composeCached(Landroid/graphics/Bitmap;J)Z
move-result v10
if-nez v10, :fail
invoke-virtual {v1, v4, v4}, Landroid/graphics/Bitmap;->getPixel(II)I
move-result v10
if-ne v10, v9, :fail
const/4 v5, 0x1
invoke-virtual/range {v0 .. v5}, Lshiraz/runtime/ActivityTransition;->start(Landroid/graphics/Bitmap;Landroid/content/Context;[IZZ)V
invoke-virtual {v0}, Lshiraz/runtime/ActivityTransition;->isRunning()Z
move-result v10
if-nez v10, :fail
invoke-virtual {v0}, Lshiraz/runtime/ActivityTransition;->close()V
invoke-virtual {v1}, Landroid/graphics/Bitmap;->recycle()V
return-void
:fail
new-instance v0, Ljava/lang/AssertionError;
invoke-direct {v0}, Ljava/lang/AssertionError;-><init>()V
throw v0
.end method

.method private panels()V
.locals 9
new-instance v0, Landroid/app/Dialog;
invoke-direct {v0, p0}, Landroid/app/Dialog;-><init>(Landroid/content/Context;)V
new-instance v1, Landroid/view/View;
invoke-direct {v1, p0}, Landroid/view/View;-><init>(Landroid/content/Context;)V
new-instance v2, Lshiraz/runtime/DialogOverlay$Entry;
const/4 v3, 0x0
invoke-direct {v2, v0, v1, v3}, Lshiraz/runtime/DialogOverlay$Entry;-><init>(Landroid/app/Dialog;Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V
const/16 v4, 0x64
const/16 v5, 0xc8
iput v4, v2, Lshiraz/runtime/DialogOverlay$Entry;->width:I
iput v5, v2, Lshiraz/runtime/DialogOverlay$Entry;->height:I
invoke-virtual {v1, v3, v3, v4, v5}, Landroid/view/View;->layout(IIII)V
invoke-virtual {v2}, Lshiraz/runtime/DialogOverlay$Entry;->shirazEntranceDuration()J
move-result-wide v6
long-to-int v6, v6
const/16 v7, 0x96
if-ne v6, v7, :fail
new-instance v6, Landroid/animation/ValueAnimator;
invoke-direct {v6}, Landroid/animation/ValueAnimator;-><init>()V
iput v3, v2, Lshiraz/runtime/DialogOverlay$Entry;->alpha:F
invoke-virtual {v2, v6}, Lshiraz/runtime/DialogOverlay$Entry;->shirazPanelPosition(Landroid/animation/ValueAnimator;)V
iget v6, v2, Lshiraz/runtime/DialogOverlay$Entry;->alpha:F
const v7, 0x3f800000
cmpl-float v8, v6, v7
if-nez v8, :fail
iget v6, v2, Lshiraz/runtime/DialogOverlay$Entry;->translationY:F
const v7, 0x40e00000
cmpl-float v8, v6, v7
if-nez v8, :fail
invoke-virtual {v1, v3, v3, v4, v4}, Landroid/view/View;->layout(IIII)V
invoke-virtual {v2}, Lshiraz/runtime/DialogOverlay$Entry;->shirazEntranceDuration()J
move-result-wide v6
long-to-int v6, v6
const/16 v7, 0xdc
if-ne v6, v7, :fail
return-void
:fail
new-instance v0, Ljava/lang/AssertionError;
invoke-direct {v0}, Ljava/lang/AssertionError;-><init>()V
throw v0
.end method

.method private curves()V
.locals 8
new-instance v0, Landroid/graphics/Path;
invoke-direct {v0}, Landroid/graphics/Path;-><init>()V
const/4 v1, 0x0
const v2, 0x3f800000
const v3, 0x3f000000
invoke-virtual {v0, v1, v1}, Landroid/graphics/Path;->moveTo(FF)V
invoke-virtual {v0, v2, v2}, Landroid/graphics/Path;->lineTo(FF)V
new-instance v4, Landroid/view/animation/PathInterpolator;
invoke-direct {v4, v0}, Landroid/view/animation/PathInterpolator;-><init>(Landroid/graphics/Path;)V
new-instance v5, Landroid/view/animation/PathInterpolator;
invoke-direct {v5, v0}, Landroid/view/animation/PathInterpolator;-><init>(Landroid/graphics/Path;)V
invoke-virtual {v0}, Landroid/graphics/Path;->reset()V
invoke-virtual {v0, v1, v1}, Landroid/graphics/Path;->moveTo(FF)V
invoke-virtual {v0, v3, v1}, Landroid/graphics/Path;->lineTo(FF)V
invoke-virtual {v0, v2, v2}, Landroid/graphics/Path;->lineTo(FF)V
new-instance v6, Landroid/view/animation/PathInterpolator;
invoke-direct {v6, v0}, Landroid/view/animation/PathInterpolator;-><init>(Landroid/graphics/Path;)V
invoke-virtual {v4, v3}, Landroid/view/animation/PathInterpolator;->getInterpolation(F)F
move-result v4
invoke-virtual {v5, v3}, Landroid/view/animation/PathInterpolator;->getInterpolation(F)F
move-result v5
invoke-virtual {v6, v3}, Landroid/view/animation/PathInterpolator;->getInterpolation(F)F
move-result v6
cmpl-float v7, v4, v5
if-nez v7, :fail
cmpl-float v7, v5, v3
if-nez v7, :fail
cmpl-float v7, v6, v1
if-nez v7, :fail
return-void
:fail
new-instance v0, Ljava/lang/AssertionError;
invoke-direct {v0}, Ljava/lang/AssertionError;-><init>()V
throw v0
.end method
"#;
