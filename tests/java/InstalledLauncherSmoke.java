// SPDX-License-Identifier: GPL-3.0-only
package shiraz.runtime;

import android.content.Intent;
import android.os.BinderTransport;
import android.os.ParcelFileDescriptor;
import java.nio.charset.StandardCharsets;
import java.util.Properties;
import java.util.concurrent.TimeUnit;

/** Exercise the registered launcher handoff over a real Binder transport on ART. */
public final class InstalledLauncherSmoke {
    private static final String PKG = "test.installed";
    private static final String ALIAS = PKG + ".Launcher";
    private static final String SHA = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private static final String ID = "\"uid\":10001,\"package\":\"" + PKG + "\",\"apk_sha256\":\"" + SHA + "\"";
    private static final String ACTIVITY = "{\"ok\":true,\"activity\":{" + ID
            + ",\"requested_component\":\"" + ALIAS + "\",\"component\":\"test.installed.Main\","
            + "\"process\":\"" + PKG + "\",\"launch_mode\":0}";

    private static void reply(int channel, String operation, String response, int... descriptors)
            throws Exception {
        try (NativeIpc.Packet packet = NativeIpc.receive(channel)) {
            String request = new String(packet.bytes, StandardCharsets.UTF_8);
            if (!request.contains("\"op\":\"" + operation + "\"")) throw new AssertionError(request);
            if (operation.equals("open_activity") && (!request.contains(ALIAS)
                    || !request.contains(SHA) || !request.contains("\"expected_uid\":10001")))
                throw new AssertionError(request);
            NativeIpc.send(channel, response.getBytes(StandardCharsets.UTF_8), descriptors);
        }
    }

    public static void main(String[] args) throws Exception {
        int[] control = NativeIpc.pair(), activity = NativeIpc.pair();
        try (ServiceBrokerClient client = new ServiceBrokerClient(control[0]);
             ParcelFileDescriptor server = ParcelFileDescriptor.adoptFd(control[1]);
             ParcelFileDescriptor sender = ParcelFileDescriptor.adoptFd(activity[0]);
             ActivityLaunchEndpoint endpoint = new ActivityLaunchEndpoint(PKG, ALIAS, 10000);
             BinderTransport receiver = new BinderTransport(activity[1], endpoint, 10000)) {
            java.lang.reflect.Field field = RuntimeBroker.class.getDeclaredField("client");
            field.setAccessible(true);
            field.set(null, client);
            final Throwable[] failure = new Throwable[1];
            Thread broker = new Thread(new Runnable() { public void run() {
                try {
                    String metadata = "{\"ok\":true,\"more\":false,\"metadata\":{"
                            + "\"package\":\"" + PKG + "\",\"uid\":\"10001\",\"sha256\":\"" + SHA + "\","
                            + "\"sourceDir\":\"fixture.apk\",\"dataDir\":\"data\","
                            + "\"activity.count\":\"1\",\"activity.0.name\":\"test.installed.Main\","
                            + "\"alias.count\":\"1\",\"alias.0.name\":\"" + ALIAS + "\",\"alias.0.target\":\"test.installed.Main\","
                            + "\"launcher.count\":\"1\",\"launcher.0.name\":\"" + ALIAS + "\",\"launcher.0.target\":\"test.installed.Main\"}}";
                    // Lookup in the store, then revalidate at dispatch.
                    reply(server.getFd(), "package_metadata_stream", metadata);
                    reply(server.getFd(), "package_metadata_stream", metadata);
                    reply(server.getFd(), "resolve_activity", ACTIVITY + "}");
                    reply(server.getFd(), "open_activity", ACTIVITY + ",\"lease\":\"" + SHA.substring(0,32) + "\"}", sender.getFd());
                    reply(server.getFd(), "release_activity", "{\"ok\":true}");
                } catch (Throwable e) {
                    failure[0] = e;
                    try { server.close(); } catch (Exception ignored) {}
                }
            }});
            broker.setDaemon(true);
            broker.start();
            Properties facts = new Properties();
            facts.setProperty("package","test.store");
            HostPackageManager packages = new HostPackageManager(facts, null);
            ActivityLaunchQueue queue = new ActivityLaunchQueue(new ActivityLaunchResolver("test.store", packages));
            Intent open = packages.getLaunchIntentForPackage(PKG);
            if (open == null || !ALIAS.equals(open.getComponent().getClassName())) throw new AssertionError("lookup");
            open.putExtra("private", "ignore");
            try {
                queue.enqueue(new Intent(open).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION));
                throw new AssertionError("grant accepted");
            } catch (UnsupportedOperationException expected) {}
            queue.enqueue(open);
            Intent received = endpoint.await(3, TimeUnit.SECONDS);
            if (!open.getComponent().equals(received.getComponent()) || received.hasExtra("private")
                    || !received.hasCategory(Intent.CATEGORY_LAUNCHER)) throw new AssertionError("wrong launch");
            broker.join(3000);
            if (broker.isAlive()) throw new AssertionError("lease not released");
            if (failure[0] != null) throw new AssertionError(failure[0]);
            field.set(null, null);
            queue.close();
        }
        System.out.println("INSTALLED_LAUNCHER_OK");
    }
}
