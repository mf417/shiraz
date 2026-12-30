// SPDX-License-Identifier: GPL-3.0-only
package org.shiraz.fixture;
import android.content.res.Resources;
import android.graphics.*;
import android.graphics.drawable.*;
public final class SelectorFixture {
 private static final int ENABLED=16842910,CHECKED=16842912;
 private static void check(boolean ok,String message){if(!ok)throw new AssertionError(message);}
 private static void pixel(Drawable d,int color){Bitmap b=Bitmap.createBitmap(8,8,Bitmap.Config.ARGB_8888);try{d.setBounds(0,0,8,8);d.draw(new Canvas(b));check(b.getPixel(4,4)==color,"Selected pixels");}finally{b.recycle();}}
 private static class Sized extends ColorDrawable {public int getIntrinsicWidth(){return 9;}public int getIntrinsicHeight(){return 11;}public boolean getPadding(Rect out){out.set(1,2,3,4);return true;}}
 private static final class Frames implements Drawable.Callback {
  Runnable pending;
  public void invalidateDrawable(Drawable who) {}
  public void scheduleDrawable(Drawable who, Runnable task, long when) {
   check(pending == null, "Only one fade callback should be scheduled");
   pending = task;
  }
  public void unscheduleDrawable(Drawable who, Runnable task) {
   if (pending == task) pending = null;
  }
  void advance() {
   check(pending != null, "Fade has no pending frame");
   Runnable frame = pending;
   pending = null;
   frame.run();
  }
 }

 private static void checkFades(Resources resources) {
  // A message search highlight is an XML selector with an exit fade.
  int id = resources.getIdentifier("fade_selector", "drawable", "org.shiraz.fixture");
  StateListDrawable d = (StateListDrawable) resources.getDrawable(id);
  Frames frames = new Frames();
  d.setCallback(frames);
  Drawable normal = d.getCurrent();
  d.setState(new int[]{CHECKED});
  Drawable checked = d.getCurrent();
  check(checked != normal && normal.isVisible() && checked.isVisible(), "Both layers remain visible");
  pixel(d, Color.BLUE);
  check(frames.pending != null, "XML exit fade scheduled");
  d.jumpToCurrentState();
  check(frames.pending == null && !normal.isVisible(), "Jump retires the outgoing child");
  pixel(d, Color.GREEN);

  d.setEnterFadeDuration(2000);
  d.setExitFadeDuration(3000);
  d.setState(new int[0]);
  check(normal.getAlpha() == 0 && checked.getAlpha() == 255, "Initial crossfade alpha");
  d.setBounds(1, 2, 6, 8);
  check(normal.getBounds().equals(checked.getBounds()), "Resize moves both layers");
  android.os.SystemClock.sleep(48);
  frames.advance();
  int incoming = normal.getAlpha(), outgoing = checked.getAlpha();
  check(incoming > 0 && incoming < 255 && outgoing > 0 && outgoing < 255, "Intermediate alpha");
  d.setAlpha(128);
  // ColorDrawable rounds the base color's alpha after each modulation.
  check(Math.abs(normal.getAlpha() - 128 * incoming / 255) <= 1
    && Math.abs(checked.getAlpha() - 128 * outgoing / 255) <= 1,
    "The container alpha scales both children");
  Runnable stale = frames.pending;
  int partial = normal.getAlpha();
  d.setState(new int[]{CHECKED});
  check(normal.getAlpha() == partial, "Interrupted fade does not flash");
  Runnable latest = frames.pending;
  check(stale != null && latest != null && stale != latest, "Reversal replaces the frame callback");
  stale.run();
  check(frames.pending == latest && normal.getAlpha() == partial, "Ignore a retired callback");
  d.setVisible(false, false);
  check(!normal.isVisible() && !checked.isVisible() && frames.pending == null, "Hiding ends the fade");
  d.setVisible(true, false);
  check(checked.getAlpha() == 128 && !normal.isVisible(), "Restored selector uses full parent alpha");

  d.setAlpha(255);
  d.setEnterFadeDuration(1);
  d.setExitFadeDuration(1);
  d.setState(new int[0]);
  android.os.SystemClock.sleep(5);
  frames.advance();
  check(!checked.isVisible() && frames.pending == null, "Fade ends without rescheduling");
  pixel(d, Color.BLUE);
  d.setEnterFadeDuration(0);
  d.setExitFadeDuration(0);
  d.setState(new int[]{CHECKED});
  check(frames.pending == null && !normal.isVisible(), "Zero duration switches immediately");
  pixel(d, Color.GREEN);
  StateListDrawable sparse = new StateListDrawable();
  sparse.setEnterFadeDuration(1);
  sparse.setExitFadeDuration(1);
  Drawable one = new ColorDrawable(Color.BLUE);
  sparse.addState(new int[]{CHECKED}, one);
  sparse.setState(new int[]{CHECKED});
  android.os.SystemClock.sleep(5);
  sparse.setCallback(frames);
  pixel(sparse, Color.BLUE);
  check(frames.pending == null, "A fade started before attachment can finish on draw");
  sparse.setState(new int[0]);
  check(sparse.getCurrent() == null && one.isVisible(), "A missing match can still fade out");
  android.os.SystemClock.sleep(5);
  frames.advance();
  check(!one.isVisible() && frames.pending == null, "No-match fade releases its last child");
  pixel(sparse, Color.TRANSPARENT);
  try {
   d.setExitFadeDuration(-1);
   throw new AssertionError("Negative duration accepted");
  } catch (IllegalArgumentException expected) {}
 }

 public static void check(Resources resources){
  int[] positive={ENABLED,-CHECKED};check(android.util.StateSet.stateSetMatches(positive,new int[]{ENABLED,0,CHECKED}),"State zero terminator");check(!android.util.StateSet.stateSetMatches(positive,new int[]{ENABLED,CHECKED}),"Negative state rejects");check(android.util.StateSet.stateSetMatches(new int[]{CHECKED},CHECKED)&&!android.util.StateSet.stateSetMatches(new int[]{-CHECKED},CHECKED),"Single state matching");check(android.util.StateSet.stateSetMatches(android.util.StateSet.WILD_CARD,(int[])null)&&android.util.StateSet.isWildCard(android.util.StateSet.NOTHING),"Wildcard/null semantics");int[] trimmed=android.util.StateSet.trimStateSet(new int[]{ENABLED,CHECKED,0},2);check(trimmed.length==2&&trimmed[1]==CHECKED&&android.util.StateSet.trimStateSet(trimmed,2)==trimmed,"Trim state array and identity");
  StateListDrawable d=new StateListDrawable();ColorDrawable checked=new ColorDrawable(Color.GREEN),normal=new ColorDrawable(Color.BLUE);d.addState(new int[]{CHECKED},checked);d.addState(new int[0],normal);
  check(d.isStateful()&&d instanceof DrawableContainer&&d.getCurrent()==normal,"Initial wildcard selection");pixel(d,Color.BLUE);d.setState(new int[]{ENABLED,CHECKED});check(d.getCurrent()==checked&&!normal.isVisible()&&checked.isVisible(),"Checked child visibility");pixel(d,Color.GREEN);check(!d.setState(new int[]{ENABLED,CHECKED}),"Repeated state unchanged");
  d.setAlpha(128);check(checked.getAlpha()==128,"Selected alpha");d.setState(new int[]{ENABLED});check(normal.getAlpha()==128,"Alpha follows selection");d.setAlpha(255);
  d.setVisible(false,false);check(!normal.isVisible(),"Parent hides active child");d.setState(new int[]{CHECKED});check(!checked.isVisible(),"Hidden state switch stays hidden");d.setVisible(true,false);
  final int[] events={0,0};d.setCallback(new Drawable.Callback(){public void invalidateDrawable(Drawable who){events[0]++;}public void scheduleDrawable(Drawable who,Runnable task,long when){events[1]++;}public void unscheduleDrawable(Drawable who,Runnable task){events[1]--;}});int before=events[0];normal.invalidateSelf();check(events[0]==before,"Inactive child does not invalidate parent");checked.invalidateSelf();check(events[0]==before+1,"Active child invalidates parent");Runnable task=new Runnable(){public void run(){}};normal.scheduleSelf(task,0);checked.scheduleSelf(task,0);check(events[1]==1,"Only active child schedules");checked.unscheduleSelf(task);check(events[1]==0,"Active callback cancellation");
  StateListDrawable sparse=new StateListDrawable();sparse.addState(new int[]{CHECKED},new Sized());check(sparse.getCurrent()==null&&sparse.getIntrinsicWidth()==-1,"No match clears active child");sparse.setState(new int[]{CHECKED});check(sparse.getIntrinsicWidth()==9&&sparse.getIntrinsicHeight()==11,"Selected dimensions");Rect padding=new Rect();check(sparse.getPadding(padding)&&padding.equals(new Rect(1,2,3,4)),"Constant padding across states");sparse.setState(new int[0]);check(sparse.getCurrent()==null,"Leaving match clears selection");
  int[] spec={CHECKED};StateListDrawable copy=new StateListDrawable();Drawable one=new ColorDrawable(Color.RED);copy.addState(spec,one);spec[0]=ENABLED;copy.setState(new int[]{CHECKED});check(copy.getCurrent()==one,"State spec copied");
  int id=resources.getIdentifier("state_selector","drawable","org.shiraz.fixture");Drawable xml=resources.getDrawable(id);check(xml instanceof StateListDrawable,"Compiled selector class");check(xml.getIntrinsicWidth()==-1&&xml.getIntrinsicHeight()==-1,"Selector ignores root size attributes like Android");pixel(xml,Color.RED);xml.setState(new int[]{ENABLED});pixel(xml,Color.BLUE);xml.setState(new int[]{ENABLED,CHECKED});pixel(xml,Color.GREEN);xml.setState(new int[]{CHECKED});pixel(xml,Color.RED);
  checkFades(resources);
  System.out.println("SELECTOR_STATE_RENDER_LIFECYCLE_OK");
 }
}
