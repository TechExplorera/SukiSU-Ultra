package com.sukisu.nova.ui.screen.extensions

import androidx.compose.runtime.Immutable
import com.sukisu.nova.ui.util.getKsuDaemonPath
import com.sukisu.nova.ui.util.withNewRootShell
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/** How a tunable is edited; mirrors `Kind` in ksud's kernel_tuner_probe.rs. */
internal enum class TunableKind { Choice, Int, Info }

@Immutable
internal data class Tunable(
    val path: String,
    val name: String,
    val kind: TunableKind,
    val value: String,
    val options: List<String>,
    val min: Long?,
    val max: Long?,
    val unit: String,
    val locked: Boolean,
    val saved: Boolean,
) {
    val editable: Boolean get() = kind != TunableKind.Info

    /** Validates a draft value the way the kernel/ksud will. */
    fun accepts(draft: String): Boolean = when (kind) {
        TunableKind.Info -> false
        TunableKind.Choice -> draft in options
        TunableKind.Int -> draft.toLongOrNull()?.let { v ->
            (min == null || v >= min) && (max == null || v <= max)
        } == true
    }
}

@Immutable
internal data class TunableGroup(
    val category: String,
    val label: String,
    val tunables: List<Tunable>,
)

@Immutable
internal data class TunerProbe(
    /** Kernel has the kernel_tuner extension (locks available). */
    val supported: Boolean,
    val hooked: Boolean,
    val blocked: Long,
    val capacity: Int,
    val groups: List<TunableGroup>,
)

internal object KernelTunerRepository {
    private fun quote(value: String): String = "'" + value.replace("'", "'\\''") + "'"

    private suspend fun command(args: String): String = withContext(Dispatchers.IO) {
        withNewRootShell {
            val output = mutableListOf<String>()
            val errors = mutableListOf<String>()
            val result = newJob()
                .add("${quote(getKsuDaemonPath())} extension kernel-tuner $args")
                .to(output, errors).exec()
            check(result.isSuccess) {
                errors.joinToString("\n").ifBlank {
                    output.joinToString("\n").ifBlank { "kernel-tuner $args failed" }
                }
            }
            output.joinToString("\n")
        }
    }

    suspend fun probe(): TunerProbe = parseProbe(JSONObject(command("probe")))

    suspend fun set(path: String, value: String, lock: Boolean, save: Boolean) {
        val args = buildString {
            append("set --path ").append(quote(path))
            append(" --value=").append(quote(value))
            if (lock) append(" --lock")
            if (save) append(" --save")
        }
        command(args)
    }

    suspend fun forget(path: String) {
        command("forget --path ${quote(path)}")
    }

    suspend fun reset() {
        command("reset")
    }

    internal fun parseProbe(json: JSONObject): TunerProbe = TunerProbe(
        supported = json.optBoolean("supported"),
        hooked = json.optBoolean("hooked"),
        blocked = json.optLong("blocked"),
        capacity = json.optInt("capacity"),
        groups = json.optJSONArray("groups").objects().map { g ->
            TunableGroup(
                category = g.optString("category"),
                label = g.optString("label"),
                tunables = g.optJSONArray("tunables").objects().map(::parseTunable),
            )
        },
    )

    private fun parseTunable(t: JSONObject) = Tunable(
        path = t.getString("path"),
        name = t.optString("name"),
        kind = when (t.optString("kind")) {
            "choice" -> TunableKind.Choice
            "int" -> TunableKind.Int
            else -> TunableKind.Info
        },
        value = t.optString("value"),
        options = t.optJSONArray("options").strings(),
        min = if (t.has("min")) t.getLong("min") else null,
        max = if (t.has("max")) t.getLong("max") else null,
        unit = t.optString("unit"),
        locked = t.optBoolean("locked"),
        saved = t.optBoolean("saved"),
    )

    private fun JSONArray?.objects(): List<JSONObject> =
        if (this == null) emptyList() else (0 until length()).map { getJSONObject(it) }

    private fun JSONArray?.strings(): List<String> =
        if (this == null) emptyList() else (0 until length()).map { getString(it) }
}
