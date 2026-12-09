package com.sukisu.nova.ui.screen.extensions

import androidx.compose.runtime.Immutable
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Draft of the tunable being edited in the dialog. */
@Immutable
internal data class TunerEdit(
    val tunable: Tunable,
    val value: String = tunable.value,
    val lock: Boolean = tunable.locked,
    val save: Boolean = tunable.saved,
) {
    val valid: Boolean get() = tunable.accepts(value.trim())
}

@Immutable
internal data class KernelTunerState(
    val busy: Boolean = true,
    val loaded: Boolean = false,
    val probe: TunerProbe? = null,
    /** null = all categories */
    val category: String? = null,
    val edit: TunerEdit? = null,
    val error: String? = null,
    val applied: Boolean = false,
) {
    val categories: List<String>
        get() = probe?.groups?.map { it.category }?.distinct().orEmpty()

    val visibleGroups: List<TunableGroup>
        get() = probe?.groups?.filter { category == null || it.category == category }.orEmpty()
}

internal class KernelTunerViewModel : ViewModel() {
    private val state = MutableStateFlow(KernelTunerState())
    val uiState = state.asStateFlow()

    init { reload() }

    private inline fun run(crossinline block: suspend () -> Unit) {
        if (state.value.busy && state.value.loaded) return
        state.update { it.copy(busy = true, error = null, applied = false) }
        viewModelScope.launch {
            try {
                block()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                state.update { it.copy(error = e.localizedMessage ?: e.toString()) }
            } finally {
                state.update { it.copy(busy = false) }
            }
        }
    }

    private suspend fun refresh() {
        val probe = KernelTunerRepository.probe()
        state.update { s ->
            s.copy(
                probe = probe,
                loaded = true,
                category = s.category?.takeIf { c -> probe.groups.any { it.category == c } },
            )
        }
    }

    fun reload() = run { refresh() }

    fun selectCategory(category: String?) = state.update { it.copy(category = category) }

    fun startEdit(tunable: Tunable) {
        if (!tunable.editable) return
        state.update { it.copy(edit = TunerEdit(tunable), error = null, applied = false) }
    }

    fun cancelEdit() = state.update { it.copy(edit = null) }

    fun editValue(value: String) = state.update { s -> s.copy(edit = s.edit?.copy(value = value)) }

    fun editLock(lock: Boolean) = state.update { s -> s.copy(edit = s.edit?.copy(lock = lock)) }

    fun editSave(save: Boolean) = state.update { s -> s.copy(edit = s.edit?.copy(save = save)) }

    fun applyEdit() {
        val edit = state.value.edit ?: return
        if (!edit.valid) return
        state.update { it.copy(edit = null) }
        run {
            KernelTunerRepository.set(edit.tunable.path, edit.value.trim(), edit.lock, edit.save)
            refresh()
            state.update { it.copy(applied = true) }
        }
    }

    fun forgetEdit() {
        val edit = state.value.edit ?: return
        state.update { it.copy(edit = null) }
        run {
            KernelTunerRepository.forget(edit.tunable.path)
            refresh()
        }
    }

    fun resetAll() = run {
        KernelTunerRepository.reset()
        refresh()
        state.update { it.copy(applied = true) }
    }
}
