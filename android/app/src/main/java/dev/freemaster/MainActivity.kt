package dev.freemaster

import android.app.ActivityManager
import android.content.Context
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.freemaster.core.FmException
import dev.freemaster.core.NativeCore
import org.json.JSONObject
import java.io.File

class MainActivity : ComponentActivity() {
    private lateinit var core: NativeCore
    private val stateFile get() = File(filesDir, "state.txt")

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        // Let VMs use at most ~half of the phone's RAM so the host stays smooth.
        val mi = ActivityManager.MemoryInfo()
        (getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager).getMemoryInfo(mi)
        val budgetMb = ((mi.totalMem / (1024 * 1024)) / 2).toInt().coerceIn(512, 8192)

        val saved = runCatching { stateFile.readText() }.getOrNull()
        core = (saved?.let { NativeCore.restore(it, maxVms = 8, ramBudgetMb = budgetMb) })
            ?: NativeCore.create(maxVms = 8, ramBudgetMb = budgetMb)

        setContent { MaterialTheme { Screen() } }
    }

    override fun onStop() {
        super.onStop()
        core.save()?.let { runCatching { stateFile.writeText(it) } }
    }

    override fun onDestroy() {
        core.close()
        super.onDestroy()
    }

    @OptIn(ExperimentalMaterial3Api::class)
    @Composable
    private fun Screen() {
        var state by remember { mutableStateOf(core.state()) }
        var message by remember { mutableStateOf<String?>(null) }

        fun act(block: () -> Unit) {
            message = try { block(); null } catch (e: FmException) { e.message }
            state = core.state()
        }

        Scaffold(
            topBar = { TopAppBar(title = { Text(stringResource(R.string.app_name)) }) },
            floatingActionButton = {
                ExtendedFloatingActionButton(onClick = {
                    val n = state.getJSONArray("vms").length() + 1
                    act { core.createVm("VM $n") }
                }) { Text(stringResource(R.string.add_vm)) }
            },
        ) { pad ->
            Column(Modifier.padding(pad).padding(16.dp)) {
                Text(stringResource(R.string.ram_used, state.optInt("ram_used_mb"), state.optInt("ram_budget_mb")))
                message?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                Spacer(Modifier.height(8.dp))
                val vms = state.getJSONArray("vms")
                if (vms.length() == 0) Text(stringResource(R.string.no_vms))
                LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    items((0 until vms.length()).map { vms.getJSONObject(it) }, key = { it.getInt("id") }) { vm ->
                        VmCard(vm, ::act)
                    }
                }
            }
        }
    }

    @Composable
    private fun VmCard(vm: JSONObject, act: (() -> Unit) -> Unit) {
        val id = vm.getInt("id")
        val st = vm.getString("state")
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(12.dp)) {
                Text(vm.getString("name"), style = MaterialTheme.typography.titleMedium)
                Text("Android ${vm.getString("android")} · ${vm.getInt("ram_mb")} MB · ${vm.getString("renderer")} · $st")
                if (!vm.isNull("last_error")) Text(vm.getString("last_error"), color = MaterialTheme.colorScheme.error)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (st == "stopped" || st == "error")
                        TextButton({ act { core.start(id) } }) { Text(stringResource(R.string.start)) }
                    if (st == "running") TextButton({ act { core.pause(id) } }) { Text(stringResource(R.string.pause)) }
                    if (st == "paused") TextButton({ act { core.resume(id) } }) { Text(stringResource(R.string.resume)) }
                    if (st == "running" || st == "paused")
                        TextButton({ act { core.stop(id) } }) { Text(stringResource(R.string.stop)) }
                    if (st == "stopped" || st == "error")
                        TextButton({ act { core.delete(id) } }) { Text(stringResource(R.string.delete)) }
                }
            }
        }
    }
}
