package site.zenotes.android

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.animation.Crossfade
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import coil.Coil
import coil.ImageLoader
import site.zenotes.android.ui.MainViewModel
import site.zenotes.android.ui.screens.AuthScreen
import site.zenotes.android.ui.screens.NoteEditorScreen
import site.zenotes.android.ui.screens.NotesListScreen
import site.zenotes.android.ui.theme.ZeNotesTheme

class MainActivity : ComponentActivity() {
    private val viewModel: MainViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()

        // Configure Coil globally to use our authenticated OkHttpClient so media loads cleanly & caches reliably
        Coil.setImageLoader(
            ImageLoader.Builder(applicationContext)
                .okHttpClient(viewModel.api.httpClient)
                .crossfade(true)
                .build()
        )

        handleIncomingSendIntent(intent)

        setContent {
            ZeNotesTheme {
                val state by viewModel.uiState.collectAsState()
                val snackbarHostState = remember { SnackbarHostState() }

                LaunchedEffect(state.message) {
                    val msg = state.message
                    if (!msg.isNullOrBlank() && state.user != null) {
                        snackbarHostState.showSnackbar(msg)
                        viewModel.showMessage(null)
                    }
                }

                Surface(
                    modifier = Modifier.fillMaxSize(),
                    color = MaterialTheme.colorScheme.background
                ) {
                    Box(modifier = Modifier.fillMaxSize()) {
                        when {
                            state.isBootstrapping -> {
                                Box(
                                    modifier = Modifier.fillMaxSize(),
                                    contentAlignment = Alignment.Center
                                ) {
                                    CircularProgressIndicator()
                                }
                            }

                            state.user == null -> {
                                AuthScreen(
                                    apiBaseUrl = state.apiBaseUrl,
                                    isSubmitting = state.isSubmittingAuth,
                                    errorMessage = state.message,
                                    onUpdateApiBaseUrl = viewModel::updateApiBaseUrl,
                                    onLogin = viewModel::login,
                                    onRegister = viewModel::register
                                )
                            }

                            else -> {
                                Crossfade(
                                    targetState = state.activeEditorNote != null,
                                    label = "MainOrEditor"
                                ) { isEditing ->
                                    val draft = state.activeEditorNote
                                    if (isEditing && draft != null) {
                                        NoteEditorScreen(
                                            draft = draft,
                                            isSaving = state.isSavingNote,
                                            isUploadingImage = state.isUploadingImage,
                                            resolveMediaUrl = viewModel.api::mediaUrl,
                                            onAttachImages = viewModel::attachImagesToDraft,
                                            onRemoveImage = viewModel::removeMediaFromDraft,
                                            onSave = viewModel::saveEditorDraft,
                                            onDelete = viewModel::deleteNote,
                                            onCancel = viewModel::closeEditor
                                        )
                                    } else {
                                        NotesListScreen(
                                            state = state,
                                            resolveMediaUrl = viewModel.api::mediaUrl,
                                            onSearchQueryChange = viewModel::setSearchQuery,
                                            onSelectTag = viewModel::selectTag,
                                            onSelectColor = viewModel::selectColorFilter,
                                            onTogglePinnedOnly = viewModel::togglePinnedOnly,
                                            onClearFilters = viewModel::clearFilters,
                                            onToggleLayout = viewModel::toggleLayoutMode,
                                            onRefresh = { viewModel.refreshNotes(silent = false) },
                                            onNewNote = { viewModel.openNewNote() },
                                            onNewPhotoNote = { uris -> viewModel.openNewNoteWithImages(uris) },
                                            onOpenNote = viewModel::openNoteForEdit,
                                            onToggleNotePin = viewModel::toggleNotePin,
                                            onDeleteNote = viewModel::deleteNote,
                                            onLogout = viewModel::logout
                                        )
                                    }
                                }
                            }
                        }

                        // Global SnackbarHost so feedback is always visible on both list and editor screens
                        SnackbarHost(
                            hostState = snackbarHostState,
                            modifier = Modifier
                                .align(Alignment.BottomCenter)
                                .navigationBarsPadding()
                                .imePadding()
                                .padding(bottom = 12.dp)
                        )
                    }
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIncomingSendIntent(intent)
    }

    private fun handleIncomingSendIntent(intent: Intent?) {
        if (intent == null) return
        val action = intent.action
        val type = intent.type ?: return

        when {
            action == Intent.ACTION_SEND && type == "text/plain" -> {
                val sharedText = intent.getStringExtra(Intent.EXTRA_TEXT)
                if (!sharedText.isNullOrBlank()) {
                    viewModel.openNewNote(sharedText)
                    intent.action = Intent.ACTION_MAIN
                }
            }

            action == Intent.ACTION_SEND && type.startsWith("image/") -> {
                val uri = getParcelableExtraCompat(intent, Intent.EXTRA_STREAM)
                val sharedText = intent.getStringExtra(Intent.EXTRA_TEXT).orEmpty()
                if (uri != null) {
                    viewModel.openNewNoteWithImages(listOf(uri), sharedText)
                    intent.action = Intent.ACTION_MAIN
                }
            }

            action == Intent.ACTION_SEND_MULTIPLE && type.startsWith("image/") -> {
                val uris = getParcelableArrayListExtraCompat(intent, Intent.EXTRA_STREAM)
                val sharedText = intent.getStringExtra(Intent.EXTRA_TEXT).orEmpty()
                if (!uris.isNullOrEmpty()) {
                    viewModel.openNewNoteWithImages(uris, sharedText)
                    intent.action = Intent.ACTION_MAIN
                }
            }
        }
    }

    @Suppress("DEPRECATION")
    private fun getParcelableExtraCompat(intent: Intent, name: String): Uri? {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableExtra(name, Uri::class.java)
        } else {
            intent.getParcelableExtra(name)
        }
    }

    @Suppress("DEPRECATION")
    private fun getParcelableArrayListExtraCompat(intent: Intent, name: String): ArrayList<Uri>? {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableArrayListExtra(name, Uri::class.java)
        } else {
            intent.getParcelableArrayListExtra(name)
        }
    }
}
