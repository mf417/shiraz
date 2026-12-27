// SPDX-License-Identifier: GPL-3.0-only
//! Exercise launch metadata and bulk reads on standalone ART.
use std::fs::{File, write};
use std::io::Write;
use std::path::Path;

pub(super) fn inputs(dir: &Path) {
    let manifest = shiraz_apk::inspect_manifest(
        br#"
        <manifest xmlns:android="http://schemas.android.com/apk/res/android" package="test.links">
          <application><activity android:name=".Link" android:exported="true">
            <intent-filter>
              <action android:name="android.intent.action.VIEW"/>
              <data android:scheme="https"/>
              <data android:host="example.org" android:port="8443"/>
              <data android:pathPrefix="/go/"/>
            </intent-filter>
          </activity></application>
        </manifest>
    "#,
    )
    .unwrap();
    let props =
        shiraz_apk::metadata::application_metadata(&manifest, "example.apk", "data").unwrap();
    write(
        dir.join("links.properties"),
        shiraz_wire::properties::properties_text(&props),
    )
    .unwrap();
    let mut zip = zip::ZipWriter::new(File::create(dir.join("example.apk")).unwrap());
    zip.start_file("assets/large", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&vec![42; 131_073]).unwrap();
    zip.finish().unwrap();
}

pub(super) const PROBE: &str = r#".class public Lshiraz/test/LaunchChecks;
.super Ljava/lang/Object;

.method public static run()V
.locals 6
invoke-static {}, Lshiraz/test/LaunchChecks;->remap()V
new-instance v0, Ljava/util/Properties;
invoke-direct {v0}, Ljava/util/Properties;-><init>()V
new-instance v1, Ljava/io/FileInputStream;
const-string v2, "links.properties"
invoke-direct {v1, v2}, Ljava/io/FileInputStream;-><init>(Ljava/lang/String;)V
invoke-virtual {v0, v1}, Ljava/util/Properties;->load(Ljava/io/InputStream;)V
invoke-virtual {v1}, Ljava/io/FileInputStream;->close()V
new-instance v1, Lshiraz/runtime/HostPackageManager;
const/4 v2, 0x0
invoke-direct {v1, v0, v2}, Lshiraz/runtime/HostPackageManager;-><init>(Ljava/util/Properties;Landroid/content/Context;)V
const-string v0, "https://example.org:8443/go/one"
const/4 v2, 0x1
invoke-static {v1, v0, v2}, Lshiraz/test/LaunchChecks;->matches(Landroid/content/pm/PackageManager;Ljava/lang/String;I)V
const/4 v2, 0x0
const-string v0, "https://other.example.org:8443/go/one"
invoke-static {v1, v0, v2}, Lshiraz/test/LaunchChecks;->matches(Landroid/content/pm/PackageManager;Ljava/lang/String;I)V
const-string v0, "https://example.org/go/one"
invoke-static {v1, v0, v2}, Lshiraz/test/LaunchChecks;->matches(Landroid/content/pm/PackageManager;Ljava/lang/String;I)V
const-string v0, "https://example.org:8443/other"
invoke-static {v1, v0, v2}, Lshiraz/test/LaunchChecks;->matches(Landroid/content/pm/PackageManager;Ljava/lang/String;I)V
const-string v0, "example.apk"
const/16 v1, 0x100
invoke-static {v0, v1, v1}, Landroid/content/res/Resources;->shirazOpen(Ljava/lang/String;II)Landroid/content/res/Resources;
move-result-object v0
invoke-virtual {v0}, Landroid/content/res/Resources;->getAssets()Landroid/content/res/AssetManager;
move-result-object v1
const-string v2, "large"
invoke-virtual {v1, v2}, Landroid/content/res/AssetManager;->open(Ljava/lang/String;)Ljava/io/InputStream;
move-result-object v1
const v2, 0x20004
new-array v2, v2, [B
const/4 v3, 0x1
const v4, 0x20002
invoke-virtual {v1, v2, v3, v4}, Ljava/io/InputStream;->read([BII)I
move-result v5
const v4, 0x20001
if-ne v4, v5, :fail
aget-byte v5, v2, v4
const/16 v3, 0x2a
if-ne v3, v5, :fail
invoke-virtual {v1}, Ljava/io/InputStream;->available()I
move-result v5
if-nez v5, :fail
invoke-virtual {v1, v2}, Ljava/io/InputStream;->read([B)I
move-result v5
const/4 v4, -0x1
if-ne v4, v5, :fail
invoke-virtual {v1}, Ljava/io/InputStream;->close()V
invoke-virtual {v0}, Landroid/content/res/Resources;->shirazClose()V
return-void
:fail
new-instance v0, Ljava/lang/AssertionError;
const-string v1, "bulk APK asset read"
invoke-direct {v0, v1}, Ljava/lang/AssertionError;-><init>(Ljava/lang/Object;)V
throw v0
.end method


.method private static remap()V
.locals 4
new-instance v0, Lshiraz/runtime/ActivityWindowState;
const/4 v1, 0x1
const/4 v2, 0x0
invoke-direct {v0, v1}, Lshiraz/runtime/ActivityWindowState;-><init>(Z)V
invoke-virtual {v0, v1}, Lshiraz/runtime/ActivityWindowState;->focus(Z)Z
invoke-virtual {v0, v2}, Lshiraz/runtime/ActivityWindowState;->focus(Z)Z
move-result v3
if-nez v3, :fail
invoke-virtual {v0, v1}, Lshiraz/runtime/ActivityWindowState;->visibility(Z)Z
move-result v3
if-nez v3, :fail
invoke-virtual {v0, v2}, Lshiraz/runtime/ActivityWindowState;->visibility(Z)Z
move-result v3
if-nez v3, :fail
invoke-virtual {v0, v1}, Lshiraz/runtime/ActivityWindowState;->visibility(Z)Z
move-result v3
if-nez v3, :ok
:fail
new-instance v0, Ljava/lang/AssertionError;
const-string v1, "resume touch-only window before its next press"
invoke-direct {v0, v1}, Ljava/lang/AssertionError;-><init>(Ljava/lang/Object;)V
throw v0
:ok
return-void
.end method

.method private static matches(Landroid/content/pm/PackageManager;Ljava/lang/String;I)V
.locals 3
new-instance v0, Landroid/content/Intent;
const-string v1, "android.intent.action.VIEW"
invoke-static {p1}, Landroid/net/Uri;->parse(Ljava/lang/String;)Landroid/net/Uri;
move-result-object v2
invoke-direct {v0, v1, v2}, Landroid/content/Intent;-><init>(Ljava/lang/String;Landroid/net/Uri;)V
const/4 v1, 0x0
invoke-virtual {p0, v0, v1}, Landroid/content/pm/PackageManager;->queryIntentActivities(Landroid/content/Intent;I)Ljava/util/List;
move-result-object v0
invoke-interface {v0}, Ljava/util/List;->size()I
move-result v0
if-eq v0, p2, :ok
new-instance v0, Ljava/lang/AssertionError;
invoke-direct {v0, p1}, Ljava/lang/AssertionError;-><init>(Ljava/lang/Object;)V
throw v0
:ok
return-void
.end method
"#;
