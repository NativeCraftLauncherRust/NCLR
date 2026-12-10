package dev.nclr.smoke;

import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerLifecycleEvents;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerTickEvents;
import net.minecraft.network.chat.Component;

/**
 * The smallest Fabric mod that shows whether the NCLR Java bridge works on a device.
 *
 * It says so in chat when the world opens, then once every ten seconds. Seeing the
 * line means Fabric Loader loaded this jar, ran its entrypoint, Fabric API delivered
 * the server events, and NCLR carried the line back into the game chat.
 */
public final class Smoke implements ModInitializer {
    private static final String GREETING = "[NCLR] Fabric loaded; Java mods are running";
    private static final String HEARTBEAT = "[NCLR] Java tick %d, players online: %d";

    @Override
    public void onInitialize() {
        ServerLifecycleEvents.SERVER_STARTED.register(server -> {
            server.getPlayerList().broadcastSystemMessage(Component.literal(GREETING), false);
        });
        ServerTickEvents.END_SERVER_TICK.register(server -> {
            long tick = server.getTickCount();
            if (tick > 0 && tick % 200 == 0) {
                int online = server.getPlayerList().getPlayers().size();
                server.getPlayerList().broadcastSystemMessage(
                        Component.literal(String.format(HEARTBEAT, tick, online)), false);
            }
        });
    }
}
