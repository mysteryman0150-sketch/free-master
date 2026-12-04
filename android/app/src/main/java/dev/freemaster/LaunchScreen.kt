package dev.freemaster

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.freemaster.core.HostSnapshot
import org.json.JSONObject

private const val FLAG_CONTACTS = 1
private const val FLAG_SMS = 2
private const val FLAG_DEVICE_ID = 4
private const val FLAG_NETWORK = 8

/** Screen shown before a game starts: what the session will look like, heat/battery warnings, privacy. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun LaunchScreen(
    vm: JSONObject,
    app: JSONObject,
    host: HostSnapshot,
    message: String?,
    busy: Boolean,
    onBack: () -> Unit,
    onLaunchVm: () -> Unit,
    onLaunchNormal: () -> Unit,
    onFlags: (Int) -> Unit,
    onRemove: () -> Unit,
) {
    val s = vm.getJSONObject("settings")
    val pkg = app.getString("package")
    val label = app.getString("label")
    val flags = (if (app.getBoolean("hide_contacts")) FLAG_CONTACTS else 0) or
        (if (app.getBoolean("hide_sms")) FLAG_SMS else 0) or
        (if (app.getBoolean("hide_device_id")) FLAG_DEVICE_ID else 0) or
        (if (app.getBoolean("block_network")) FLAG_NETWORK else 0)

    val fps = vm.getInt("effective_fps")
    val maxFps = vm.getInt("max_fps")
    val fpsText = if (fps != maxFps) "$maxFps→$fps FPS" else "$fps FPS"

    fun toggle(bit: Int, on: Boolean) = onFlags(if (on) flags or bit else flags and bit.inv())

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(label, maxLines = 1) },
                navigationIcon = { TextButton(onClick = onBack) { Text(stringResource(R.string.back)) } },
            )
        },
    ) { pad ->
        Column(
            Modifier.padding(pad).padding(16.dp).verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Card(
                Modifier.fillMaxWidth(),
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.primaryContainer),
            ) {
                Row(
                    Modifier.padding(20.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    AppIcon(pkg, 72.dp)
                    Column {
                        Text(label, style = MaterialTheme.typography.titleLarge)
                        Text(pkg, style = MaterialTheme.typography.bodySmall)
                    }
                }
            }

            if (host.thermal >= 1) InfoCard(stringResource(R.string.warn_hot), warning = true)
            if (host.batteryPct < 20 && !host.charging) InfoCard(stringResource(R.string.warn_battery), warning = true)
            InfoCard(stringResource(R.string.engine_notice))
            message?.let { Text(it, color = MaterialTheme.colorScheme.error) }

            Text(stringResource(R.string.session_title), style = MaterialTheme.typography.titleMedium)
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Pill("Android ${s.getString("android")}")
                Pill("${s.getString("ram_mb")} MB")
                Pill("${vm.getInt("effective_cores")} CPU")
                Pill(fpsText)
                Pill("${s.getString("width")}×${s.getString("height")}")
                Pill(s.getString("renderer"))
            }
            Pill(stringResource(R.string.host_battery, host.batteryPct))

            Text(stringResource(R.string.privacy_title), style = MaterialTheme.typography.titleMedium)
            Text(stringResource(R.string.policy_note), style = MaterialTheme.typography.bodySmall)
            SettingSwitch(stringResource(R.string.iso_contacts), flags and FLAG_CONTACTS != 0) { toggle(FLAG_CONTACTS, it) }
            SettingSwitch(stringResource(R.string.iso_sms), flags and FLAG_SMS != 0) { toggle(FLAG_SMS, it) }
            SettingSwitch(stringResource(R.string.iso_device_id), flags and FLAG_DEVICE_ID != 0) { toggle(FLAG_DEVICE_ID, it) }
            SettingSwitch(stringResource(R.string.iso_network), flags and FLAG_NETWORK != 0) { toggle(FLAG_NETWORK, it) }

            Button(onClick = onLaunchVm, enabled = !busy, modifier = Modifier.fillMaxWidth().height(56.dp)) {
                if (busy) {
                    CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                    Spacer(Modifier.width(12.dp))
                    Text(stringResource(R.string.launching_in_vm))
                } else {
                    Text(stringResource(R.string.launch_in_vm), style = MaterialTheme.typography.titleMedium)
                }
            }
            OutlinedButton(onClick = onLaunchNormal, enabled = !busy, modifier = Modifier.fillMaxWidth()) {
                Text(stringResource(R.string.launch_normal))
            }
            TextButton(onClick = onRemove, modifier = Modifier.fillMaxWidth()) {
                Text(stringResource(R.string.remove_from_library))
            }
        }
    }
}
