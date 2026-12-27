import { useState, useEffect, useMemo, useRef } from 'react';
import { useEditor, EditorContent } from '@tiptap/react';
import { Note, NoteColor } from '@/types/note';
import {
  X,
  Pin,
  Palette,
  Image,
  Tag as TagIcon,
  Loader2,
  Bold,
  Italic,
  List,
  ListOrdered,
  Copy,
  Check,
  Trash2,
  Sparkles,
  Paperclip,
  FolderUp,
  Share2,
  Download,
  FileText,
  Folder,
  Archive,
  MoreHorizontal,
  Type,
} from 'lucide-react';
import { noteContentToTipTapHtml, tipTapHtmlToNoteContent } from '@/lib/note-editor-serialization';
import { copyText, imagesFromClipboard } from '@/lib/clipboard';
import { createNoteEditorExtensions } from '@/lib/note-tiptap-extensions';
import { noteMediaUrl } from '@/lib/note-media';
import { dragHasFiles, filesFromDrop } from '@/lib/drop-files';
import { cn } from '@/lib/utils';
import * as api from '@/lib/api';
import { ApiError } from '@/lib/api-error';
import { toast } from 'sonner';
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { ShareDialog } from './ShareDialog';
import { useNotes } from '@/hooks/useNotes';
import { db } from '@/offline/db';
import { processSyncQueue } from '@/offline/syncEngine';
import JSZip from 'jszip';

function formatFileSize(bytes: number): string {
  if (!bytes || bytes === 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

interface NoteDialogProps {
  note: Note | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onUpdate: (id: string, updates: Partial<Omit<Note, 'id'>>) => void;
  onDelete: (id: string) => void;
  onTogglePin: (id: string) => void;
}

const colorOptions: { color: NoteColor; label: string; className: string }[] = [
  { color: 'white', label: 'Default', className: 'bg-note-default' },
  { color: 'yellow', label: 'Cream', className: 'bg-note-cream' },
  { color: 'green', label: 'Mint', className: 'bg-note-mint' },
  { color: 'blue', label: 'Sky', className: 'bg-note-sky' },
  { color: 'pink', label: 'Rose', className: 'bg-note-rose' },
  { color: 'purple', label: 'Lavender', className: 'bg-note-lavender' },
];

const colorClasses: Record<NoteColor, string> = {
  white: 'bg-note-default',
  yellow: 'bg-note-cream',
  green: 'bg-note-mint',
  blue: 'bg-note-sky',
  pink: 'bg-note-rose',
  purple: 'bg-note-lavender',
};

const editorShellClass = `
  min-h-[12rem] w-full min-w-0
  prose prose-sm dark:prose-invert max-w-none text-[15px] leading-relaxed text-foreground/90
  [overflow-wrap:anywhere] [&_pre]:max-w-full [&_pre]:overflow-x-auto
  [&_ul]:my-1 [&_ol]:my-1 [&_blockquote]:border-border
  [&_code]:rounded [&_code]:bg-foreground/8 [&_code]:px-0.5 [&_code]:text-[0.9em]
  focus-within:outline-none
`;

const arraysEqual = (a: string[], b: string[]) =>
  a.length === b.length && a.every((item, index) => item === b[index]);

export function NoteDialog({
  note,
  open,
  onOpenChange,
  onUpdate,
  onDelete,
  onTogglePin,
}: NoteDialogProps) {
  const [titleText, setTitleText] = useState('');
  const [showColorPicker, setShowColorPicker] = useState(false);
  const [showFormatBar, setShowFormatBar] = useState(false);
  const [showTagsRow, setShowTagsRow] = useState(false);
  const [tagsText, setTagsText] = useState('');
  const [copiedContent, setCopiedContent] = useState(false);

  const imageInputRef = useRef<HTMLInputElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const folderInputRef = useRef<HTMLInputElement>(null);
  const tagsInputRef = useRef<HTMLInputElement>(null);

  const [mediaUploading, setMediaUploading] = useState(false);
  const [filesUploading, setFilesUploading] = useState(false);
  const [dragOver, setDragOver] = useState(false);
  const dragDepth = useRef(0);
  const [downloadingZip, setDownloadingZip] = useState(false);
  const [shareDialogOpen, setShareDialogOpen] = useState(false);
  const [analyzing, setAnalyzing] = useState(false);
  const editorWrapRef = useRef<HTMLDivElement>(null);
  const pasteImagesRef = useRef<(files: File[]) => void>(() => {});

  const { uploadFiles, deleteFile } = useNotes();

  const ensureNoteSynced = async (noteId: string) => {
    const local = await db.notes.get(noteId);
    if (local && local.syncStatus !== 'synced') {
      await processSyncQueue();
    }
  };

  const handleCopyContent = async () => {
    if (!editor && !note) return;
    const body = editor ? tipTapHtmlToNoteContent(editor.getHTML()) : note?.content || '';
    const contentToCopy = [titleText.trim(), body.trim()].filter(Boolean).join('\n\n');
    if (!contentToCopy) {
      toast.info('Note is empty');
      return;
    }
    try {
      await copyText(contentToCopy);
      setCopiedContent(true);
      toast.success('Copied to clipboard');
      setTimeout(() => setCopiedContent(false), 2000);
    } catch {
      toast.error('Copy failed');
    }
  };

  const handleFileInputChange = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(e.target.files ?? []);
    e.target.value = '';
    if (files.length === 0 || !note) return;
    setFilesUploading(true);
    try {
      await ensureNoteSynced(note.id);
      await uploadFiles(note.id, files);
      toast.success(`Uploaded ${files.length} file(s)`);
    } catch (err) {
      toast.error(err instanceof ApiError ? err.message : `Upload failed: ${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setFilesUploading(false);
    }
  };

  const handleFolderInputChange = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(e.target.files ?? []);
    e.target.value = '';
    if (files.length === 0 || !note) return;
    const paths = files.map((f) => (f as any).webkitRelativePath || f.name);
    setFilesUploading(true);
    try {
      await ensureNoteSynced(note.id);
      await uploadFiles(note.id, files, paths);
      toast.success(`Uploaded ${files.length} file(s) from folder`);
    } catch (err) {
      toast.error(err instanceof ApiError ? err.message : `Folder upload failed: ${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setFilesUploading(false);
    }
  };

  const uploadDroppedFiles = async (data: DataTransfer) => {
    if (!note || filesUploading) return;
    const dropped = await filesFromDrop(data);
    if (dropped.length === 0) return;

    const plainImages = dropped.filter((d) => d.file.type.startsWith('image/') && !d.path?.includes('/'));
    const otherFiles = dropped.filter((d) => !d.file.type.startsWith('image/') || d.path?.includes('/'));

    for (const img of plainImages) {
      await uploadAndInsertImage(img.file);
    }

    if (otherFiles.length > 0) {
      setFilesUploading(true);
      try {
        await ensureNoteSynced(note.id);
        await uploadFiles(
          note.id,
          otherFiles.map((item) => item.file),
          otherFiles.map((item) => item.path),
        );
        toast.success(`Uploaded ${otherFiles.length} file(s)`);
      } catch (err) {
        toast.error(err instanceof ApiError ? err.message : `Upload failed: ${err instanceof Error ? err.message : String(err)}`);
      } finally {
        setFilesUploading(false);
      }
    }
  };

  const onFileDragEnter = (e: React.DragEvent) => {
    if (!dragHasFiles(e.dataTransfer)) return;
    e.preventDefault();
    dragDepth.current += 1;
    setDragOver(true);
  };

  const onFileDragOver = (e: React.DragEvent) => {
    if (!dragHasFiles(e.dataTransfer)) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = 'copy';
  };

  const onFileDragLeave = (e: React.DragEvent) => {
    if (!dragHasFiles(e.dataTransfer)) return;
    dragDepth.current = Math.max(0, dragDepth.current - 1);
    if (dragDepth.current === 0) setDragOver(false);
  };

  const onFileDrop = (e: React.DragEvent) => {
    if (!dragHasFiles(e.dataTransfer)) return;
    e.preventDefault();
    e.stopPropagation();
    dragDepth.current = 0;
    setDragOver(false);
    void uploadDroppedFiles(e.dataTransfer);
  };

  const handleDownloadAllZip = async () => {
    if (!note?.files || note.files.length === 0) return;
    setDownloadingZip(true);
    try {
      const zip = new JSZip();
      for (const f of note.files) {
        const downloadUrl = api.getNoteFileDownloadUrl(note.id, f.id);
        const res = await api.fetchNoteFileRaw(downloadUrl);
        if (!res.ok) throw new Error(`Failed to download: ${f.filename}`);
        const blob = await res.blob();
        const zipPath = f.path ? f.path : f.filename;
        zip.file(zipPath, blob);
      }
      const zipBlob = await zip.generateAsync({ type: 'blob' });
      const url = URL.createObjectURL(zipBlob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `${(note.title || 'note').replace(/[\\/:*?"<>|]/g, '_')}-files.zip`;
      document.body.appendChild(a);
      a.click();
      document.body.removeChild(a);
      URL.revokeObjectURL(url);
      toast.success('ZIP downloaded');
    } catch {
      toast.error('Failed to download ZIP');
    } finally {
      setDownloadingZip(false);
    }
  };

  const extensions = useMemo(() => createNoteEditorExtensions('Note'), []);

  const editor = useEditor({
    extensions,
    content: '<p></p>',
    shouldRerenderOnTransaction: true,
    editorProps: {
      attributes: {
        class: 'tiptap focus:outline-none min-h-[12rem]',
      },
      handlePaste: (_view, event) => {
        const images = imagesFromClipboard(event.clipboardData);
        if (images.length === 0) return false;
        event.preventDefault();
        pasteImagesRef.current(images);
        return true;
      },
    },
  });

  const uploadAndInsertImage = async (file: File) => {
    if (!note || !editor) return;
    setMediaUploading(true);
    try {
      await ensureNoteSynced(note.id);
      const { id } = await api.uploadNoteMedia(note.id, file);
      editor
        .chain()
        .focus()
        .setImage({
          src: noteMediaUrl(note.id, id),
          alt: 'image',
          mediaId: id,
        } as { src: string; alt?: string; mediaId: string })
        .run();
      queueMicrotask(() => {
        const content = tipTapHtmlToNoteContent(editor.getHTML());
        onUpdate(note.id, { content });
      });
    } catch (err) {
      toast.error(
        err instanceof ApiError ? err.message : 'Image upload failed. Try again later.',
      );
    } finally {
      setMediaUploading(false);
    }
  };

  pasteImagesRef.current = (files) => {
    void (async () => {
      for (const file of files) await uploadAndInsertImage(file);
    })();
  };

  useEffect(() => {
    if (!open || !note) return;
    setTitleText(note.title ?? '');
    const initialTags = (note.tags || []).join(', ');
    setTagsText(initialTags);
    setShowTagsRow(Boolean(initialTags));
    setShowColorPicker(false);
    setShowFormatBar(false);
  }, [open, note?.id]);

  useEffect(() => {
    if (!editor || !open || !note) return;
    const currentMd = tipTapHtmlToNoteContent(editor.getHTML());
    const targetMd = (note.content ?? '').trim();
    if (currentMd === targetMd && editor.getText().length > 0) return;
    const html = noteContentToTipTapHtml(note.content ?? '', note.id);
    editor.commands.setContent(html, { emitUpdate: false });
  }, [editor, open, note?.id, note?.content]);

  const persistChanges = () => {
    if (!note) return;

    const nextTitle = titleText.trim() || null;
    const tags = tagsText
      .split(',')
      .map((t) => t.trim().replace(/^#/, ''))
      .filter(Boolean);
    const nextContent = editor ? tipTapHtmlToNoteContent(editor.getHTML()) : note.content ?? '';

    const titleChanged = (nextTitle ?? '') !== (note.title ?? '');
    const contentChanged = nextContent !== (note.content ?? '');
    const tagsChanged = !arraysEqual(tags, note.tags ?? []);
    if (!titleChanged && !contentChanged && !tagsChanged) return;

    onUpdate(note.id, {
      title: nextTitle ?? undefined,
      content: nextContent,
      tags,
    });
  };

  const handleSave = () => {
    persistChanges();
    onOpenChange(false);
  };

  const handleDialogOpenChange = (nextOpen: boolean) => {
    if (!nextOpen) persistChanges();
    onOpenChange(nextOpen);
  };

  const handleDelete = () => {
    if (!note) return;
    if (!window.confirm('Delete this note? This action cannot be undone.')) return;
    onDelete(note.id);
    onOpenChange(false);
  };

  const handleAnalyze = async () => {
    if (!note || analyzing) return;
    persistChanges();
    setAnalyzing(true);
    try {
      await ensureNoteSynced(note.id);
      const result = await api.analyzeNote(note.id, { append: true, lang: 'zh' });
      if (result.note) {
        onUpdate(note.id, {
          content: result.note.content,
          updatedAt: result.note.updatedAt,
        });
        if (editor) {
          const html = noteContentToTipTapHtml(result.note.content ?? '', note.id);
          editor.commands.setContent(html, { emitUpdate: false });
        }
      }
      const warn =
        result.ocrErrors?.length > 0
          ? ` (${result.ocrErrors.length} image OCR warning(s))`
          : '';
      toast.success(`AI summary generated${warn}`);
    } catch (err) {
      toast.error(err instanceof ApiError ? err.message : 'Analysis failed, try again later');
    } finally {
      setAnalyzing(false);
    }
  };

  if (!note) return null;

  return (
    <Dialog open={open} onOpenChange={handleDialogOpenChange} modal={false}>
      <DialogContent
        overlayClassName="bg-black/50 backdrop-blur-[2px]"
        className={cn(
          colorClasses[note.color],
          'max-w-2xl rounded-3xl border p-5 sm:p-6 shadow-2xl ring-1 ring-foreground/10 gap-0 max-h-[90vh] overflow-y-auto outline-none sm:rounded-3xl',
          dragOver ? 'border-primary ring-2 ring-primary/40' : 'border-border/70',
        )}
        onDragEnter={onFileDragEnter}
        onDragOver={onFileDragOver}
        onDragLeave={onFileDragLeave}
        onDrop={onFileDrop}
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          requestAnimationFrame(() => {
            editor?.commands.focus('end');
          });
        }}
      >
        <DialogTitle className="sr-only">Edit note</DialogTitle>

        {/* Minimal Top-Right Actions (Pin + Close) */}
        <div className="absolute top-4 right-4 flex items-center gap-0.5 z-10">
          <button
            type="button"
            onClick={() => onTogglePin(note.id)}
            className={`p-2 rounded-xl hover:bg-foreground/8 transition-colors ${
              note.pinned ? 'text-primary' : 'text-muted-foreground hover:text-foreground'
            }`}
            title={note.pinned ? 'Unpin' : 'Pin'}
          >
            <Pin className={`w-4.5 h-4.5 ${note.pinned ? 'fill-current' : ''}`} />
          </button>
          <button
            type="button"
            onClick={() => handleDialogOpenChange(false)}
            className="p-2 rounded-xl hover:bg-foreground/8 transition-colors text-muted-foreground hover:text-foreground"
            title="Close"
          >
            <X className="w-4.5 h-4.5" />
          </button>
        </div>

        {/* Seamless Title Input */}
        <input
          type="text"
          value={titleText}
          onChange={(e) => setTitleText(e.target.value)}
          placeholder="Title"
          className="w-full bg-transparent text-xl font-semibold text-foreground placeholder:text-muted-foreground/50 focus:outline-none pr-20 mb-3"
        />

        {/* Seamless Editor Canvas */}
        <div ref={editorWrapRef} data-note-dialog-editor className={`${editorShellClass} relative`}>
          {dragOver && (
            <div className="pointer-events-none absolute inset-0 z-10 flex items-center justify-center rounded-2xl border-2 border-dashed border-primary bg-primary/10 text-sm font-medium text-primary">
              Drop images or files to attach
            </div>
          )}
          <EditorContent editor={editor} />
        </div>

        <input
          ref={imageInputRef}
          type="file"
          accept="image/*"
          multiple
          className="sr-only"
          tabIndex={-1}
          onChange={async (e) => {
            const files = Array.from(e.target.files ?? []);
            e.target.value = '';
            for (const file of files) {
              await uploadAndInsertImage(file);
            }
          }}
        />
        <input
          ref={fileInputRef}
          type="file"
          multiple
          className="sr-only"
          tabIndex={-1}
          onChange={handleFileInputChange}
        />
        <input
          ref={folderInputRef}
          type="file"
          multiple
          className="sr-only"
          tabIndex={-1}
          onChange={handleFolderInputChange}
          {...({ webkitdirectory: '', directory: '' } as any)}
        />

        {/* Attachments Section (only visible if note has attachments or uploading) */}
        {((note.files && note.files.length > 0) || filesUploading) && (
          <div className="mt-4 pt-3 border-t border-border/20">
            <div className="flex items-center justify-between mb-2">
              <span className="text-xs font-medium text-muted-foreground flex items-center gap-1.5">
                <Paperclip className="w-3.5 h-3.5" />
                Attachments ({note.files?.length || 0})
              </span>
              {note.files && note.files.length > 1 && (
                <button
                  type="button"
                  disabled={downloadingZip}
                  onClick={handleDownloadAllZip}
                  className="text-xs flex items-center gap-1 text-primary hover:underline disabled:opacity-50"
                >
                  {downloadingZip ? (
                    <Loader2 className="w-3 h-3 animate-spin" />
                  ) : (
                    <Archive className="w-3 h-3" />
                  )}
                  Download ZIP
                </button>
              )}
            </div>

            {filesUploading && (
              <div className="flex items-center gap-2 p-2.5 rounded-xl bg-foreground/[0.03] border border-border/40 text-xs text-muted-foreground mb-2 animate-pulse">
                <Loader2 className="w-4 h-4 animate-spin text-primary" />
                <span>Uploading files...</span>
              </div>
            )}

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 max-h-44 overflow-y-auto pr-1">
              {note.files?.map((f) => {
                const isFolderItem = Boolean(f.path && f.path.includes('/'));
                return (
                  <div
                    key={f.id}
                    className="flex items-center justify-between p-2 rounded-xl bg-foreground/[0.04] border border-border/40 hover:bg-foreground/[0.07] transition-colors text-xs"
                  >
                    <button
                      type="button"
                      onClick={() => {
                        api.downloadNoteFile(note.id, f.id, f.filename).catch((e: unknown) =>
                          toast.error(e instanceof ApiError ? e.message : 'Download failed'),
                        );
                      }}
                      className="flex items-center gap-2 min-w-0 flex-1 mr-2 text-left cursor-pointer"
                      title="Download file"
                    >
                      {isFolderItem ? (
                        <Folder className="w-4 h-4 text-amber-500 shrink-0" />
                      ) : (
                        <FileText className="w-4 h-4 text-blue-500 shrink-0" />
                      )}
                      <div className="min-w-0 flex-1">
                        <p className="font-medium text-foreground truncate" title={f.path || f.filename}>
                          {f.path || f.filename}
                        </p>
                        <p className="text-[11px] text-muted-foreground">
                          {formatFileSize(f.size)}
                        </p>
                      </div>
                    </button>
                    <div className="flex items-center gap-0.5 shrink-0">
                      <button
                        type="button"
                        onClick={() => {
                          api.downloadNoteFile(note.id, f.id, f.filename).catch((e: unknown) =>
                            toast.error(e instanceof ApiError ? e.message : 'Download failed'),
                          );
                        }}
                        className="p-1.5 rounded-lg hover:bg-foreground/10 text-muted-foreground hover:text-foreground transition-colors"
                        title="Download"
                      >
                        <Download className="w-3.5 h-3.5" />
                      </button>
                      <button
                        type="button"
                        onClick={async () => {
                          if (window.confirm(`Delete attachment "${f.filename}"?`)) {
                            await deleteFile(note.id, f.id);
                          }
                        }}
                        className="p-1.5 rounded-lg hover:bg-destructive/10 text-muted-foreground hover:text-destructive transition-colors"
                        title="Delete attachment"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        )}

        {/* Tags Input (shown when note has tags or user clicks Tag button) */}
        {(showTagsRow || tagsText.length > 0) && (
          <input
            ref={tagsInputRef}
            type="text"
            placeholder="Add tags (comma-separated)"
            value={tagsText}
            onChange={(e) => setTagsText(e.target.value)}
            className="w-full mt-3 pt-2.5 border-t border-border/20 text-sm bg-transparent text-foreground placeholder:text-muted-foreground/50 focus:outline-none"
          />
        )}

        {/* Collapsible Color Swatches */}
        {showColorPicker && (
          <div className="mt-3 pt-2.5 border-t border-border/20 flex items-center gap-2">
            {colorOptions.map((option) => (
              <button
                type="button"
                key={option.color}
                onClick={() => {
                  onUpdate(note.id, { color: option.color });
                  setShowColorPicker(false);
                }}
                className={`
                  w-7 h-7 rounded-full ${option.className}
                  border-2 transition-transform hover:scale-110
                  ${note.color === option.color ? 'border-primary' : 'border-border/70'}
                `}
                title={option.label}
              />
            ))}
          </div>
        )}

        {/* Collapsible Formatting Bar */}
        {showFormatBar && (
          <div className="mt-3 pt-2.5 border-t border-border/20 flex items-center gap-1">
            <button
              type="button"
              title="Bold"
              className={`p-2 rounded-lg hover:bg-foreground/8 transition-colors ${
                editor?.isActive('bold') ? 'text-foreground bg-foreground/10' : 'text-muted-foreground'
              }`}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => editor?.chain().focus().toggleBold().run()}
            >
              <Bold className="h-4 w-4" />
            </button>
            <button
              type="button"
              title="Italic"
              className={`p-2 rounded-lg hover:bg-foreground/8 transition-colors ${
                editor?.isActive('italic') ? 'text-foreground bg-foreground/10' : 'text-muted-foreground'
              }`}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => editor?.chain().focus().toggleItalic().run()}
            >
              <Italic className="h-4 w-4" />
            </button>
            <button
              type="button"
              title="Bullet list"
              className={`p-2 rounded-lg hover:bg-foreground/8 transition-colors ${
                editor?.isActive('bulletList') ? 'text-foreground bg-foreground/10' : 'text-muted-foreground'
              }`}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => editor?.chain().focus().toggleBulletList().run()}
            >
              <List className="w-4 h-4" />
            </button>
            <button
              type="button"
              title="Numbered list"
              className={`p-2 rounded-lg hover:bg-foreground/8 transition-colors ${
                editor?.isActive('orderedList') ? 'text-foreground bg-foreground/10' : 'text-muted-foreground'
              }`}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => editor?.chain().focus().toggleOrderedList().run()}
            >
              <ListOrdered className="w-4 h-4" />
            </button>
          </div>
        )}

        {/* Clean, Focused Bottom Bar */}
        <div className="mt-4 pt-3 border-t border-border/30 flex items-center gap-0.5">
          <button
            type="button"
            disabled={mediaUploading}
            onClick={() => queueMicrotask(() => imageInputRef.current?.click())}
            className="p-2 rounded-xl hover:bg-foreground/8 transition-colors text-muted-foreground hover:text-foreground disabled:opacity-50"
            title="Add image"
          >
            {mediaUploading ? <Loader2 className="w-4 h-4 animate-spin" /> : <Image className="w-4 h-4" />}
          </button>

          <button
            type="button"
            onClick={() => {
              setShowColorPicker((v) => !v);
              setShowFormatBar(false);
            }}
            className={`p-2 rounded-xl hover:bg-foreground/8 transition-colors ${
              showColorPicker ? 'bg-foreground/8 text-foreground' : 'text-muted-foreground hover:text-foreground'
            }`}
            title="Note color"
          >
            <Palette className="w-4 h-4" />
          </button>

          <button
            type="button"
            onClick={() => {
              setShowTagsRow((v) => !v);
              requestAnimationFrame(() => tagsInputRef.current?.focus());
            }}
            className={`p-2 rounded-xl hover:bg-foreground/8 transition-colors ${
              showTagsRow || tagsText ? 'bg-foreground/8 text-foreground' : 'text-muted-foreground hover:text-foreground'
            }`}
            title="Tags"
          >
            <TagIcon className="w-4 h-4" />
          </button>

          <button
            type="button"
            onClick={() => {
              setShowFormatBar((v) => !v);
              setShowColorPicker(false);
            }}
            className={`p-2 rounded-xl hover:bg-foreground/8 transition-colors ${
              showFormatBar ? 'bg-foreground/8 text-foreground' : 'text-muted-foreground hover:text-foreground'
            }`}
            title="Text formatting"
          >
            <Type className="w-4 h-4" />
          </button>

          {/* Secondary actions neatly tucked into overflow menu */}
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <button
                type="button"
                className="p-2 rounded-xl hover:bg-foreground/8 transition-colors text-muted-foreground hover:text-foreground"
                title="More actions"
              >
                {filesUploading || analyzing ? (
                  <Loader2 className="w-4 h-4 animate-spin" />
                ) : (
                  <MoreHorizontal className="w-4 h-4" />
                )}
              </button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="start" className="w-48">
              <DropdownMenuItem
                className="cursor-pointer"
                onSelect={() => fileInputRef.current?.click()}
              >
                <Paperclip className="mr-2 h-4 w-4" />
                <span>Attach files</span>
              </DropdownMenuItem>
              <DropdownMenuItem
                className="cursor-pointer"
                onSelect={() => folderInputRef.current?.click()}
              >
                <FolderUp className="mr-2 h-4 w-4" />
                <span>Attach folder</span>
              </DropdownMenuItem>
              <DropdownMenuItem
                className="cursor-pointer"
                onSelect={() => setShareDialogOpen(true)}
              >
                <Share2 className="mr-2 h-4 w-4" />
                <span>{note.share?.isPublic ? 'Manage share link' : 'Share publicly'}</span>
              </DropdownMenuItem>
              <DropdownMenuItem
                className="cursor-pointer"
                disabled={analyzing}
                onSelect={() => void handleAnalyze()}
              >
                <Sparkles className="mr-2 h-4 w-4" />
                <span>{analyzing ? 'Summarizing…' : 'AI Summary / OCR'}</span>
              </DropdownMenuItem>
              <DropdownMenuItem
                className="cursor-pointer"
                onSelect={() => void handleCopyContent()}
              >
                {copiedContent ? (
                  <Check className="mr-2 h-4 w-4 text-green-500" />
                ) : (
                  <Copy className="mr-2 h-4 w-4" />
                )}
                <span>Copy text</span>
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuItem
                className="cursor-pointer text-destructive focus:text-destructive"
                onSelect={handleDelete}
              >
                <Trash2 className="mr-2 h-4 w-4" />
                <span>Delete note</span>
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>

          <button
            type="button"
            onClick={handleSave}
            className="ml-auto px-5 py-1.5 text-sm font-medium rounded-xl bg-primary text-primary-foreground hover:bg-primary/90 transition-all duration-150 shadow-sm"
          >
            Done
          </button>
        </div>

        <ShareDialog
          note={note}
          open={shareDialogOpen}
          onOpenChange={setShareDialogOpen}
        />
      </DialogContent>
    </Dialog>
  );
}
