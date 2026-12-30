// SPDX-License-Identifier: GPL-3.0-only
package org.shiraz.fixture;
import android.os.Build;
/** Read actual SDK fields; no replacement APK or host identity is involved. */
public final class BuildFixture {
 public static void check(String expectedVersion){
  String[] releases={"8.1.0","9","10","11","12","12","13"};
  int level=Build.VERSION.SDK_INT;
  if(level<27||level>33)throw new AssertionError("Unexpected SDK "+level);
  check(expectedVersion,level,releases[level-27]);
 }
 public static void check(String expectedVersion,int sdk,String release){
  String expected="Shiraz/shiraz/linux:"+release+"/shiraz/"+expectedVersion+":host/unsigned";
  if(!expected.equals(Build.FINGERPRINT)||!("Shiraz "+expectedVersion).equals(Build.DISPLAY)||!expectedVersion.equals(Build.VERSION.INCREMENTAL))throw new AssertionError("Runtime build identity/version");
  if(!Build.TYPE.equals("host")||!Build.TAGS.equals("unsigned")||!Build.ID.equals("shiraz")||Build.VERSION.SDK_INT!=sdk||!release.equals(Build.VERSION.RELEASE))throw new AssertionError("Runtime compatibility profile");
  System.out.println("SHIRAZ_FIXTURE_BUILD_IDENTITY "+Build.FINGERPRINT);
 }
}
