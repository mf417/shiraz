// SPDX-License-Identifier: GPL-3.0-only
package android.view;
import android.graphics.*;
/** Software buffers and recorded hardware frames. A native window can be taken from a configured surface. */
public class Surface implements android.os.Parcelable {
 public static class OutOfResourcesException extends RuntimeException {public OutOfResourcesException(){}public OutOfResourcesException(String message){super(message);}}
 private static final boolean TRACE="1".equals(System.getenv("SHIRAZ_TRACE_SURFACE"));
 private int tracedFrames;
 private void trace(String event){if(TRACE&&tracedFrames++<64)System.err.println("SHIRAZ_SURFACE event="+event+" size="+width+"x"+height+" native="+(nativeWindow!=0)+" generation="+generation+" revision="+lastNativeRevision+" valid="+valid);}
 private Bitmap front,back,spare;private Canvas locked;private Thread producer;private boolean valid,accepting;private int width,height,format,generation,lockedGeneration;private long nativeWindow;
 static { System.loadLibrary("android"); }
 // Producers may run without a current GL context. Record there and let the
 // presentation thread replay the latest complete frame into a reusable target.
 private android.graphics.RenderNode recording, posted;
 private Bitmap gpuFrame;
 private boolean gpuFrameCurrent;
 private Surface delegate;private boolean proxy;private long posts,lastNativeRevision,initialNativeRevision;private boolean hasPostedFrame;
 public Surface(){}
 public Surface(SurfaceControl control) {
  delegate = control.requireProducer();
  proxy = true;
 }

 public static final int FRAME_RATE_COMPATIBILITY_DEFAULT = 0, FRAME_RATE_COMPATIBILITY_FIXED_SOURCE = 1;
 public static final int CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS = 0, CHANGE_FRAME_RATE_ALWAYS = 1;
 private float requestedFrameRate;
 public void setFrameRate(float fps, int compatibility) {
  setFrameRate(fps, compatibility, CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS);
 }
 /** A producer hint. The host display retains its own refresh rate. */
 public synchronized void setFrameRate(float fps, int compatibility, int strategy) {
  if (proxy) { target().setFrameRate(fps, compatibility, strategy); return; }
  if (!valid) throw new IllegalStateException("Surface released");
  if (!Float.isFinite(fps) || fps < 0 || compatibility < 0 || compatibility > 1
      || strategy < 0 || strategy > 1) throw new IllegalArgumentException("Invalid frame rate hint");
  requestedFrameRate = fps;
  trace("frame-rate=" + requestedFrameRate);
 }
 public void clearFrameRate() { setFrameRate(0, FRAME_RATE_COMPATIBILITY_DEFAULT); }
 private Surface(long window,int w,int h){shirazConfigure(w,h,PixelFormat.RGBA_8888);nativeWindow=window;}
 public Surface(SurfaceTexture texture){if(texture==null)throw new NullPointerException("texture");delegate=texture.shirazSurface();proxy=true;}
 private Surface target(){if(delegate==null)throw new IllegalStateException("Surface released");return delegate;}
 private static native long nativeWindowSize(long window);
 private static native long nativeWindowRevision(long window);
 public synchronized long shirazFrameNumber(){return proxy?target().shirazFrameNumber():posts+(nativeWindow==0?0:nativeWindowRevision(nativeWindow));}

 public synchronized long shirazNativeWindow() { if(proxy)return delegate==null?0:delegate.shirazNativeWindow(); if (!valid || width < 1 || height < 1) return 0; if (nativeWindow == 0) {materialize();nativeWindow = nativeCreateWindow(width, height);if(nativeWindow!=0&&front!=null){int[] pixels=new int[width*height];front.getPixels(pixels,0,width,0,0,width,height);if(!nativePostArgb(nativeWindow,pixels)){nativeReleaseWindow(nativeWindow);nativeWindow=0;}else initialNativeRevision=nativeWindowRevision(nativeWindow);}} return nativeWindow; }
 public synchronized int shirazWidth() { return proxy ? target().shirazWidth() : width; }
 public synchronized int shirazHeight() { return proxy ? target().shirazHeight() : height; }
 private static native long nativeCreateWindow(int width, int height);
 private static native boolean nativeResizeWindow(long window,int width,int height);
 private static native void nativeReleaseWindow(long window);
 private static native boolean nativePostArgb(long window, int[] pixels);
 private static native long nativeEglCreateContext();
 private static native long nativeEglCreateContextVersion(int version);
 private static native void nativeEglDestroyContext(long context);
 private static native boolean nativeEglMakeCurrent(long window, long context);
 private static native boolean nativeEglSwap(long window);
 private static native void nativeEglForgetWindow(long window);
 public static long shirazEglCreateContext() { return nativeEglCreateContext(); }
 public static long shirazEglCreateContext(int version) { return nativeEglCreateContextVersion(version); }
 private static native long nativeEglCreateSharedContext(int version, long share);
 /**
  * A context sharing objects with SHARE (an app's eglCreateContext share_context). macOS creates app contexts unshared
  * (native/from_surface.cpp), so the share must be explicit there. Linux has no such entry point: every ES 2/3
  * context already shares the backend's root context, so the share group the app asked for exists.
  */
 public static long shirazEglCreateContext(int version, long share) {
  if (share == 0) return nativeEglCreateContextVersion(version);
  try { return nativeEglCreateSharedContext(version, share); }
  catch (UnsatisfiedLinkError linux) { return nativeEglCreateContextVersion(version); }
 }
 public static void shirazEglDestroyContext(long context) { if (context != 0) nativeEglDestroyContext(context); }
 public static boolean shirazEglRelease() { return nativeEglMakeCurrent(0, 0); }
 public boolean shirazEglMakeCurrent(long context) { long window = shirazNativeWindow(); return window != 0 && context != 0 && nativeEglMakeCurrent(window, context); }
 public boolean shirazEglSwap() { long window = shirazNativeWindow(); return window != 0 && nativeEglSwap(window); }
 public long shirazOffscreenWindow(int w, int h) { shirazConfigure(w, h, PixelFormat.RGBA_8888); long window = shirazNativeWindow(); if (ShirazWindowDraw.ZERO_COPY_HOST && window != 0) nativeMarkOffscreen(window); return window; }
 // Zero-copy host natives (from_surface.cpp, macOS + Linux).
 private static native void nativeMarkOffscreen(long window);
 private static native void nativeCountCpuPublish(long window);
 private static native boolean nativeCopyArgb(long window, int[] pixels);
 boolean shirazPostArgb(int[] pixels) { long window = shirazNativeWindow(); return window != 0 && nativePostArgb(window, pixels); }
 private int[] published;
 private boolean opaque(){return format==PixelFormat.RGB_565||format==PixelFormat.RGBX_8888||format==PixelFormat.OPAQUE;}
 private void publishWindow() {
  if (nativeWindow == 0 || front == null) return;
  long revision=nativeWindowRevision(nativeWindow);if(revision==lastNativeRevision)return;
  long size=nativeWindowSize(nativeWindow);int w=(int)(size>>>32),h=(int)size;dimensions(w,h);
  if(front.getWidth()!=w||front.getHeight()!=h){front.recycle();if(spare!=null){spare.recycle();spare=null;}front=Bitmap.createBitmap(w,h,Bitmap.Config.ARGB_8888);front.setDensity(Bitmap.DENSITY_NONE);width=w;height=h;generation++;}

  if (ShirazWindowDraw.ZERO_COPY_HOST) {
   long got = ShirazWindowDraw.publish(nativeWindow,front,opaque());
   if (got >= revision) {
    lastNativeRevision=got;nativeCountCpuPublish(nativeWindow);trace("publish");
   }
   return;
  }
  int count = front.getWidth() * front.getHeight();
  if (published == null || published.length != count) published = new int[count];
  if (nativeCopyArgb(nativeWindow, published)&&revision==nativeWindowRevision(nativeWindow)){
   // EGL's backing buffer can carry alpha even when this consumer is opaque.
   // Apply the same opacity contract as the software Canvas producer path.
   if(opaque())shiraz.runtime.NativeBitmap.opaque(published,false);
   front.setPixels(published, 0, front.getWidth(), 0, 0, front.getWidth(), front.getHeight());lastNativeRevision=revision;trace("publish");if(TRACE&&tracedFrames<64){int opaque=0;boolean varied=false;for(int pixel:published){if((pixel>>>24)==255)opaque++;if(pixel!=published[0])varied=true;}System.err.println("SHIRAZ_SURFACE_PIXELS opaque="+opaque+" total="+published.length+" varied="+varied);}}
 }
 private static void dimensions(int w,int h){if(w<1||h<1||w>8192||h>8192||(long)w*h>16*1024*1024)throw new IllegalArgumentException("Surface dimensions");}
 // Geometry changes retain the EGL surface; the render thread resizes its backing buffers.
 // Destroying it here races that thread and invalidates a still-current surface.
 public synchronized void shirazConfigure(int w,int h,int pixelFormat){dimensions(w,h);if(nativeWindow!=0&&(width!=w||height!=h)){if(!nativeResizeWindow(nativeWindow,w,h))throw new OutOfResourcesException("Native surface resize failed");}Bitmap replacement=Bitmap.createBitmap(w,h,Bitmap.Config.ARGB_8888);replacement.setDensity(Bitmap.DENSITY_NONE);if(pixelFormat!=PixelFormat.RGBA_8888&&pixelFormat!=PixelFormat.TRANSLUCENT&&pixelFormat!=PixelFormat.TRANSPARENT)replacement.eraseColor(0xff000000);if(front!=null)front.recycle();if(spare!=null){spare.recycle();spare=null;}discardFrame();front=replacement;width=w;height=h;format=pixelFormat;hasPostedFrame=false;initialNativeRevision=nativeWindow==0?0:nativeWindowRevision(nativeWindow);generation++;valid=accepting=true;trace("configure");notifyAll();}
 public synchronized boolean isValid(){return proxy?delegate!=null&&delegate.isValid():valid;}
 synchronized void shirazStopProducer(){accepting=false;generation++;notifyAll();}
 public synchronized void release(){if(proxy){delegate=null;return;}lastNativeRevision=0;valid=accepting=false;generation++;if(nativeWindow!=0){nativeEglForgetWindow(nativeWindow);nativeReleaseWindow(nativeWindow);nativeWindow=0;}if(front!=null){front.recycle();front=null;}if(spare!=null){spare.recycle();spare=null;}discardFrame();published=null;notifyAll();}
 public Canvas lockCanvas(Rect dirty){return shirazLock(dirty,false);}
 synchronized Canvas shirazLock(Rect dirty,boolean nullable){if(proxy)return target().shirazLock(dirty,nullable);
  if(!awaitProducer(nullable))return null;
  materialize();
  publishWindow();
  if(spare==null){back=front.copy(Bitmap.Config.ARGB_8888,true);}else{back=spare;spare=null;front.shirazCopyPixelsInto(back);}
  if(dirty!=null)dirty.set(0,0,width,height);
  return startLock(new Canvas(back));
 }
 private Canvas startLock(Canvas canvas){
  locked=canvas;producer=Thread.currentThread();lockedGeneration=generation;return canvas;
 }
 private boolean awaitProducer(boolean nullable){
  while(valid&&accepting&&locked!=null){if(producer==Thread.currentThread())throw new IllegalStateException("Surface already locked by this thread");try{wait();}catch(InterruptedException error){Thread.currentThread().interrupt();throw new IllegalStateException("Surface lock interrupted",error);}}
  if(!valid||!accepting){if(nullable)return false;throw new IllegalStateException("Surface is invalid");}
  return true;
 }
 public synchronized Canvas lockHardwareCanvas(){
  if(proxy)return target().lockHardwareCanvas();
  awaitProducer(false);
  if(width>4096||height>4096)throw new OutOfResourcesException("Surface exceeds recording dimensions");
  android.graphics.RenderNode node=new android.graphics.RenderNode("Surface");
  node.setPosition(0,0,width,height);
  Canvas canvas=node.beginRecording();
  recording=node;
  return startLock(canvas);
 }
 private void discardFrame(){
  if(posted!=null){posted.discardDisplayList();posted=null;}
  if(gpuFrame!=null){gpuFrame.recycle();gpuFrame=null;}
  gpuFrameCurrent=false;
 }
 // Only CPU consumers (including exported ARGB windows) require pixels.
 private void materialize(){
  if(posted==null)return;
  front.eraseColor(opaque()?Color.BLACK:Color.TRANSPARENT);
  new Canvas(front).drawRenderNode(posted);
  if(opaque())front.shirazOpaque(format==PixelFormat.RGB_565);
  discardFrame();
 }
 private void publishFront(){
  if(nativeWindow==0)return;
  int count=width*height;
  if(published==null||published.length!=count)published=new int[count];
  front.getPixels(published,0,width,0,0,width,height);
  if(!nativePostArgb(nativeWindow,published))throw new IllegalStateException("Native surface post failed");
  lastNativeRevision=nativeWindowRevision(nativeWindow);
 }
 public void unlockCanvasAndPost(Canvas canvas){if(proxy){target().unlockCanvasAndPost(canvas);return;}
  synchronized(this){if(canvas==null||canvas!=locked||producer!=Thread.currentThread())throw new IllegalArgumentException("Canvas lock ownership");
   try{
    if(recording==null)canvas.setBitmap(null);
    if(!valid||lockedGeneration!=generation)return;
    if(recording!=null){
     recording.endRecording();
     if(posted!=null)posted.discardDisplayList();
     posted=recording;recording=null;gpuFrameCurrent=false;
     if(nativeWindow!=0)materialize();
    }else{
     if(opaque())back.shirazOpaque(format==PixelFormat.RGB_565);
     spare=front;front=back;back=null;
    }
    publishFront();
    posts++;hasPostedFrame=true;
   }finally{
    if(recording!=null){recording.discardDisplayList();recording=null;}
    if(back!=null)back.recycle();
    back=null;locked=null;producer=null;notifyAll();
   }
  }
 }
 synchronized int shirazCopyPixels(Rect source,Bitmap destination){
  if(proxy)return delegate==null?PixelCopy.ERROR_SOURCE_INVALID:delegate.shirazCopyPixels(source,destination);
  if(!valid||front==null)return PixelCopy.ERROR_SOURCE_INVALID;
  if(!hasPostedFrame&&(nativeWindow==0||nativeWindowRevision(nativeWindow)<=initialNativeRevision))return PixelCopy.ERROR_SOURCE_NO_DATA;
  materialize();
  long requestedAtEntry=ShirazWindowDraw.ZERO_COPY_HOST&&nativeWindow!=0?nativeWindowRevision(nativeWindow):0;
  publishWindow();
  if(ShirazWindowDraw.ZERO_COPY_HOST){if(nativeWindow!=0&&lastNativeRevision<requestedAtEntry)return PixelCopy.ERROR_TIMEOUT;}
  else if(nativeWindow!=0&&lastNativeRevision!=nativeWindowRevision(nativeWindow))return PixelCopy.ERROR_TIMEOUT;
  Rect crop=source==null?new Rect(0,0,width,height):new Rect(source);
  if(!crop.intersect(0,0,width,height))return PixelCopy.ERROR_SOURCE_INVALID;
  Canvas canvas=new Canvas(destination);
  try{Paint paint=new Paint(Paint.FILTER_BITMAP_FLAG);paint.setXfermode(new PorterDuffXfermode(PorterDuff.Mode.SRC));canvas.drawBitmap(front,crop,new Rect(0,0,destination.getWidth(),destination.getHeight()),paint);}
  finally{canvas.setBitmap(null);}
  return PixelCopy.SUCCESS;
 }
 public synchronized void shirazDraw(Canvas canvas,int width,int height){if(proxy){target().shirazDraw(canvas,width,height);return;}
  if(!valid||front==null||width<=0||height<=0)return;
  if(posted!=null&&canvas.shirazIsGpuCanvas()&&format!=PixelFormat.RGB_565){
   if(gpuFrame!=null&&!gpuFrame.shirazCurrentGpuTarget()){
    gpuFrame.recycle();gpuFrame=null;gpuFrameCurrent=false;
   }
   if(gpuFrame==null){
    gpuFrame=Bitmap.createBitmap(this.width,this.height,Bitmap.Config.ARGB_8888);
    gpuFrame.setDensity(Bitmap.DENSITY_NONE);
   }
   if(!gpuFrameCurrent){
    gpuFrame.shirazClearScreen(opaque()?Color.BLACK:Color.TRANSPARENT);
    Canvas.shirazScreen(gpuFrame).drawRenderNode(posted);
    gpuFrameCurrent=true;
   }
   canvas.drawBitmap(gpuFrame,null,new Rect(0,0,width,height),null);
   return;
  }
  materialize();
  if(ShirazWindowDraw.ZERO_COPY_HOST&&nativeWindow!=0&&canvas.shirazIsGpuCanvas()&&ShirazWindowDraw.available()&&ShirazWindowDraw.draw(canvas,nativeWindow,width,height,opaque()))return;
  publishWindow();
  if(opaque()&&canvas.shirazCopyOpaqueSurface(front,width,height))return;
  canvas.drawBitmap(front,null,new Rect(0,0,width,height),null);
 }
 private static native int nativeExportWindow(long window);
 private static native long nativeImportWindow(int descriptor);
 public int describeContents(){return CONTENTS_FILE_DESCRIPTOR;}
 public synchronized void writeToParcel(android.os.Parcel out,int flags){
  if(out==null)throw new NullPointerException("parcel");
  long window=shirazNativeWindow();
  if(window==0){out.writeInt(0);return;}
  int fd=nativeExportWindow(window);
  if(fd<0)throw new OutOfResourcesException("Cannot export Surface descriptor: "+fd);
  try(android.os.ParcelFileDescriptor descriptor=android.os.ParcelFileDescriptor.adoptFd(fd)){
   out.writeInt(1);out.writeFileDescriptor(descriptor.getFileDescriptor());
  }catch(java.io.IOException error){throw new IllegalStateException("Cannot close Surface descriptor",error);}
  if((flags&PARCELABLE_WRITE_RETURN_VALUE)!=0)release();
 }
 public synchronized void readFromParcel(android.os.Parcel in){
  if(in==null)throw new NullPointerException("parcel");
  if(locked!=null)throw new IllegalStateException("Cannot replace a locked Surface");
  int present=in.readInt();
  if(present==0){release();proxy=false;delegate=null;return;}
  if(present!=1)throw new IllegalArgumentException("Surface parcel marker");
  long imported=0;
  try(android.os.ParcelFileDescriptor descriptor=in.readFileDescriptor()){
   if(descriptor==null)throw new IllegalArgumentException("Missing Surface descriptor");
   imported=nativeImportWindow(descriptor.getFd());
   if(imported==0)throw new IllegalArgumentException("Invalid Surface descriptor");
   long size=nativeWindowSize(imported);int w=(int)(size>>>32),h=(int)size;dimensions(w,h);
   release();proxy=false;delegate=null;shirazConfigure(w,h,PixelFormat.RGBA_8888);
   nativeWindow=imported;imported=0;
  }catch(java.io.IOException error){throw new IllegalStateException("Cannot close Surface descriptor",error);}
  finally{if(imported!=0)nativeReleaseWindow(imported);}
 }
 public static final android.os.Parcelable.Creator<Surface> CREATOR=new android.os.Parcelable.Creator<Surface>(){
  public Surface createFromParcel(android.os.Parcel in){Surface surface=new Surface();surface.readFromParcel(in);return surface;}
  public Surface[] newArray(int size){return new Surface[size];}
 };
}
