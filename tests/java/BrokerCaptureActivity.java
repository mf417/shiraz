// SPDX-License-Identifier: GPL-3.0-only
package test.capture;

import android.app.Activity;
import android.content.pm.PackageManager;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.SystemClock;
import android.view.View;

import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/** A finite render can finish before a startup callback releases its resources. */
public class BrokerCaptureActivity extends Activity {
    /** Exercise the ordinary close path with a short-lived real window. */
    public static final class Interactive extends BrokerCaptureActivity {
        @Override protected void onResume() {
            super.onResume();
            getWindow().getDecorView().postDelayed(new Runnable() {
                @Override public void run() { finish(); }
            }, 100);
        }
    }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        View content = new View(this);
        content.setBackgroundColor(0xff198ccc);
        setContentView(content);
    }

    @Override protected void onDestroy() {
        super.onDestroy();
        final PackageManager packages = getPackageManager();
        final CountDownLatch running = new CountDownLatch(1);
        HandlerThread worker = new HandlerThread("capture-worker");
        worker.start();
        new Handler(worker.getLooper()).post(new Runnable() {
            @Override public void run() {
                running.countDown();
                // This operation must finish despite interruption, and needs
                // the broker even after the Activity window has closed.
                SystemClock.sleep(6000);
                try {
                    int uid = packages.getPackageUid("test.peer", 0);
                    if (!"test.peer".equals(packages.getNameForUid(uid))) {
                        throw new AssertionError("Package identity changed during capture");
                    }
                    System.out.println("ART_CAPTURE_WORKER_FINISHED");
                } catch (PackageManager.NameNotFoundException error) {
                    throw new AssertionError(error);
                }
            }
        });
        try {
            if (!running.await(2, TimeUnit.SECONDS)) throw new AssertionError("Worker never started");
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
            throw new AssertionError(error);
        }
    }
}
