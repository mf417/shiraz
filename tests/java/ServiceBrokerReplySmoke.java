// SPDX-License-Identifier: GPL-3.0-only
package shiraz.runtime;

import android.accounts.Account;
import android.content.ComponentName;
import android.content.Intent;
import android.content.IntentFilter;
import android.os.ParcelFileDescriptor;

import java.io.IOException;
import java.nio.charset.StandardCharsets;

/** Every test case has a fresh broker channel. The control socket only carries case names and acknowledgments. */
public final class ServiceBrokerReplySmoke {
    private static final String RECEIVER = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    public static void main(String[] args) throws Exception {
        int count = Integer.parseInt(args[1]);
        try (ParcelFileDescriptor control = ParcelFileDescriptor.adoptFd(Integer.parseInt(args[0]))) {
            for (int i = 0; i < count; ++i) {
                try (NativeIpc.Packet packet = NativeIpc.receive(control.getFd());
                     ParcelFileDescriptor fd = packet.takeDescriptor(0);
                     ServiceBrokerClient client = new ServiceBrokerClient(fd.detachFd())) {
                    String mode = new String(packet.bytes, StandardCharsets.UTF_8);
                    if (mode.startsWith("account-notice")) {
                        rejectNotice(client);
                    } else {
                        rejectReply(client, mode);
                    }
                }
                NativeIpc.send(control.getFd(), "{\"ok\":true}".getBytes(StandardCharsets.UTF_8), new int[0]);
            }
        }
        System.out.println("ART_BROKER_REPLIES_OK " + count);
    }

    private static void rejectNotice(ServiceBrokerClient client) throws Exception {
        String revision;
        try (ServiceBrokerClient.AccountWatch watch = client.watchAccounts()) {
            revision = watch.initialRevision;
            for (int attempt = 0; attempt < 2; ++attempt) {
                try {
                    watch.readRevision();
                    throw new AssertionError("Invalid notice accepted or closed watch reused");
                } catch (IOException expected) {
                    // Only the watch should close.
                }
            }
        }
        if (!client.accountSnapshot().revision.equals(revision)) {
            throw new AssertionError("Notice failure broke the broker channel");
        }
    }

    private static void rejectReply(ServiceBrokerClient client, String mode) throws Exception {
        try {
            request(client, mode);
            throw new AssertionError("Invalid response accepted for " + mode);
        } catch (IOException expected) {
            // A protocol error closes this client. It cannot issue another request.
        }
        try {
            client.resolve("test.target", "test.target.Worker");
            throw new AssertionError("Channel reused after " + mode);
        } catch (IOException expected) {
            // The test peer keeps its side open until it receives our acknowledgment.
        }
    }

    private static void request(ServiceBrokerClient client, String mode) throws Exception {
        Account account = new Account("fixture-user", "test.accounts");
        Intent event = new Intent("test.EVENT").setPackage("test.target");
        switch (mode) {
            case "service":
            case "frame":
                client.resolve("test.target", "test.target.Worker");
                break;
            case "provider":
                client.resolveProvider("test.data", "read");
                break;
            case "selected-sync":
                client.listSelectedSyncAdapters();
                break;
            case "sync":
                client.listSyncAdapters();
                break;
            case "job":
                client.resolveJob("test.jobs", "test.jobs.JobBrokerSmoke$Worker");
                break;
            case "account-watch":
            case "account-watch-fd":
                client.watchAccounts();
                break;
            case "account-snapshot":
                client.accountSnapshot();
                break;
            case "account":
                client.accountOperation("get_password", account, null, null, null);
                break;
            case "custom-token":
                client.prepareCustomToken(account, "fixture-token-type");
                break;
            case "activity-open":
            case "activity-open-nofd":
                client.openActivity(client.resolveActivity("test.auth", "test.auth.Login"));
                break;
            case "activity":
                client.resolveActivity("test.auth", "test.auth.Login");
                break;
            case "token-preparation":
                client.prepareToken(account, "fixture-token-type");
                break;
            case "account-list":
                client.accountOperation("list", null, "test.accounts", null, null);
                break;
            case "account-add":
                client.accountOperation("add", account, null, null, null);
                break;
            case "authenticator-open":
                client.openAuthenticator(client.resolveAuthenticator("test.accounts")).close();
                break;
            case "authenticator-resolution":
                client.resolveAuthenticator("test.accounts");
                break;
            case "authenticators":
                client.listAuthenticators();
                break;
            case "dynamic-open":
                client.openDynamicReceiver(event, null, client.queryDynamicReceivers(event, null).get(0));
                break;
            case "dynamic-query":
                client.queryDynamicReceivers(event, null);
                break;
            case "dynamic":
                client.registerDynamicReceiver(RECEIVER, new IntentFilter("test.EVENT", "text/*"), null, 0);
                break;
            case "dynamic-remove":
                client.unregisterDynamicReceiver(RECEIVER);
                break;
            case "receiver-open":
                client.openReceiver(new Intent().setComponent(
                    new ComponentName("test.target", "test.target.Receiver")), null);
                break;
            case "receiver":
                client.queryReceivers(event, null);
                break;
            case "permission":
                client.checkPermission("test.PRIVATE", "package", "test.caller");
                break;
            case "signature":
                client.compareSignatures("test.target", "test.target");
                break;
            case "lookup":
                client.lookupUid(10000);
                break;
            default:
                throw new AssertionError("Unknown client operation " + mode);
        }
    }
}
