// SPDX-License-Identifier: GPL-3.0-only
//! Compile a resource-only test APK using the toolkit from the framework build.
use std::{fs, path::Path, process::Command};

pub(super) fn inputs(root: &Path, work: &Path) {
    let aapt = std::env::var_os("AAPT2")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join(".deps/framework-res/aapt2"));
    for (name, contents) in [
        ("AndroidManifest.xml", r#"<manifest package="test.links"/>"#),
        (
            "res/values/attributes.xml",
            r#"<resources>
            <attr name="blocked" format="boolean"/>
            <attr name="dimension" format="integer"/>
            <attr name="expanded" format="boolean"/>
        </resources>"#,
        ),
        (
            "res/color/selected.xml",
            r##"<selector xmlns:android="http://schemas.android.com/apk/res/android"
            xmlns:app="http://schemas.android.com/apk/res-auto">
            <item app:expanded="true" app:blocked="false" android:color="#80ff0000" android:alpha="0.5"/>
            <item android:state_checked="true" android:color="#123456"/>
            <item android:color="#550000aa"/>
        </selector>"##,
        ),
        (
            "res/color/invalid.xml",
            r##"<selector xmlns:android="http://schemas.android.com/apk/res/android"
            xmlns:app="http://schemas.android.com/apk/res-auto">
            <item app:dimension="8" android:color="#000000"/>
            <item android:color="#ff00ff"/>
        </selector>"##,
        ),
        (
            "res/color/wrapper.xml",
            r##"<selector xmlns:android="http://schemas.android.com/apk/res/android"
            xmlns:app="http://schemas.android.com/apk/res-auto">
            <item app:expanded="true" android:color="#ff112233"/>
            <item android:color="@color/selected"/>
        </selector>"##,
        ),
        (
            "res/drawable/bordered.xml",
            r##"<shape xmlns:android="http://schemas.android.com/apk/res/android"
            android:layout_width="60dp" android:layout_height="60dp">
            <size android:height="8px" android:width="4px"/>
            <solid android:color="#123456"/>
        </shape>"##,
        ),
    ] {
        let path = work.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let framework = root.join("build/framework-res/framework-res.apk");
    for args in [
        &["compile", "--dir", "res", "-o", "compiled.zip"][..],
        &[
            "link",
            "--manifest",
            "AndroidManifest.xml",
            "-I",
            framework.to_str().unwrap(),
            "-o",
            "colors.apk",
            "compiled.zip",
        ],
    ] {
        assert!(
            Command::new(&aapt)
                .args(args)
                .current_dir(work)
                .status()
                .expect("set AAPT2 to the resource compiler from the framework build")
                .success()
        );
    }
}

pub(super) const PROBE: &str = r#".class public Lshiraz/test/SelectorChecks;
.super Ljava/lang/Object;

.method public static run()V
.locals 6
const-string v0, "colors.apk"
const/16 v1, 0x100
invoke-static {v0, v1, v1}, Landroid/content/res/Resources;->shirazOpen(Ljava/lang/String;II)Landroid/content/res/Resources;
move-result-object v0
const v1, 0x7f030000
invoke-virtual {v0, v1}, Landroid/content/res/Resources;->getDrawable(I)Landroid/graphics/drawable/Drawable;
move-result-object v1
invoke-virtual {v1}, Landroid/graphics/drawable/Drawable;->getIntrinsicWidth()I
move-result v2
const/4 v3, 0x4
if-ne v2, v3, :fail
const v1, 0x7f020001
invoke-virtual {v0, v1}, Landroid/content/res/Resources;->getColorStateList(I)Landroid/content/res/ColorStateList;
move-result-object v1
const/4 v2, 0x0
const/4 v3, 0x2
new-array v3, v3, [I
const v4, 0x7f010002
aput v4, v3, v2
invoke-virtual {v1, v3, v2}, Landroid/content/res/ColorStateList;->getColorForState([II)I
move-result v5
const v4, 0x40ff0000
if-ne v5, v4, :fail
const v4, 0x7f010000
const/4 v5, 0x1
aput v4, v3, v5
invoke-virtual {v1, v3, v2}, Landroid/content/res/ColorStateList;->getColorForState([II)I
move-result v5
const v4, 0x550000aa
if-ne v5, v4, :fail
const v1, 0x7f020000
:begin
invoke-virtual {v0, v1}, Landroid/content/res/Resources;->getColorStateList(I)Landroid/content/res/ColorStateList;
:end
:fail
new-instance v0, Ljava/lang/AssertionError;
const-string v1, "custom selector or shape attributes"
invoke-direct {v0, v1}, Ljava/lang/AssertionError;-><init>(Ljava/lang/Object;)V
throw v0
:expected
move-exception v1
const v1, 0x7f020002
invoke-virtual {v0, v1}, Landroid/content/res/Resources;->getColor(I)I
move-result v5
const v4, 0x550000aa
if-ne v5, v4, :fail
invoke-virtual {v0}, Landroid/content/res/Resources;->shirazClose()V
return-void
.catch Ljava/lang/UnsupportedOperationException; {:begin .. :end} :expected
.end method
"#;
