package com.sukisu.nova.ui.screen.extensions

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import com.sukisu.nova.R
import com.sukisu.nova.ui.LocalUiMode
import com.sukisu.nova.ui.UiMode
import com.sukisu.nova.ui.navigation3.LocalNavigator

@Composable
fun KernelTunerScreen() {
    val navigator = LocalNavigator.current
    val model: KernelTunerViewModel = viewModel()
    val state by model.uiState.collectAsStateWithLifecycle()
    val actions = KernelTunerActions(
        onBack = { navigator.pop() },
        onReload = model::reload,
        onCategory = model::selectCategory,
        onEdit = model::startEdit,
        onEditValue = model::editValue,
        onEditLock = model::editLock,
        onEditSave = model::editSave,
        onApply = model::applyEdit,
        onForget = model::forgetEdit,
        onDismissEdit = model::cancelEdit,
        onResetAll = model::resetAll,
    )
    if (LocalUiMode.current == UiMode.Miuix) {
        KernelTunerMiuix(state, actions)
    } else {
        KernelTunerMaterial(state, actions)
    }
}

internal data class KernelTunerActions(
    val onBack: () -> Unit,
    val onReload: () -> Unit,
    val onCategory: (String?) -> Unit,
    val onEdit: (Tunable) -> Unit,
    val onEditValue: (String) -> Unit,
    val onEditLock: (Boolean) -> Unit,
    val onEditSave: (Boolean) -> Unit,
    val onApply: () -> Unit,
    val onForget: () -> Unit,
    val onDismissEdit: () -> Unit,
    val onResetAll: () -> Unit,
)

@Composable
internal fun tunerCategoryTitle(category: String): String = when (category) {
    "cpu" -> stringResource(R.string.kernel_tuner_cat_cpu)
    "gpu" -> stringResource(R.string.kernel_tuner_cat_gpu)
    "devfreq" -> stringResource(R.string.kernel_tuner_cat_devfreq)
    "memory" -> stringResource(R.string.kernel_tuner_cat_memory)
    "io" -> stringResource(R.string.kernel_tuner_cat_io)
    "net" -> stringResource(R.string.kernel_tuner_cat_net)
    "sched" -> stringResource(R.string.kernel_tuner_cat_sched)
    else -> category
}

@Composable
internal fun tunerGroupTitle(group: TunableGroup): String {
    val category = tunerCategoryTitle(group.category)
    return if (group.label.isEmpty()) category else "$category · ${group.label}"
}

/** Localised label for a tunable; unknown nodes keep their file name. */
@Composable
internal fun tunerLabel(name: String): String = when (name) {
    "scaling_governor", "governor", "gpu_governor" -> stringResource(R.string.kernel_tuner_governor)
    "scaling_max_freq", "max_freq", "gpu_max_clock" -> stringResource(R.string.kernel_tuner_max_freq)
    "scaling_min_freq", "min_freq", "gpu_min_clock" -> stringResource(R.string.kernel_tuner_min_freq)
    "scaling_cur_freq", "cur_freq", "gpu_clock" -> stringResource(R.string.kernel_tuner_cur_freq)
    "gpu_busy" -> stringResource(R.string.kernel_tuner_gpu_load)
    "swappiness" -> stringResource(R.string.kernel_tuner_swappiness)
    "vfs_cache_pressure" -> stringResource(R.string.kernel_tuner_vfs_cache_pressure)
    "dirty_ratio" -> stringResource(R.string.kernel_tuner_dirty_ratio)
    "dirty_background_ratio" -> stringResource(R.string.kernel_tuner_dirty_background_ratio)
    "min_free_kbytes" -> stringResource(R.string.kernel_tuner_min_free_kbytes)
    "disksize" -> stringResource(R.string.kernel_tuner_zram_size)
    "comp_algorithm" -> stringResource(R.string.kernel_tuner_zram_algorithm)
    "scheduler" -> stringResource(R.string.kernel_tuner_io_scheduler)
    "read_ahead_kb" -> stringResource(R.string.kernel_tuner_read_ahead)
    "tcp_congestion_control" -> stringResource(R.string.kernel_tuner_tcp_congestion)
    else -> name
}

/** Human-readable value: frequencies in MHz, sizes in KB/MB. */
internal fun formatTunerValue(value: String, unit: String): String {
    val n = value.toLongOrNull() ?: return value
    return when (unit) {
        "khz" -> "${n / 1000} MHz"
        "hz" -> if (n >= 1_000_000) "${n / 1_000_000} MHz" else "$n Hz"
        "kb" -> "$n KB"
        "b" -> if (n >= 1 shl 20) "${n shr 20} MB" else "$n B"
        "%" -> "$n %"
        "cs" -> "$n cs"
        else -> value
    }
}

internal fun Tunable.rangeHint(): String? = when {
    min != null && max != null -> "$min – $max"
    min != null -> "≥ $min"
    max != null -> "≤ $max"
    else -> null
}
