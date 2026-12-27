import { useState, useEffect, useRef } from 'react';
import { createPortal } from 'react-dom';
import { useQueryClient } from '@tanstack/react-query';
import {
  Image,
  Plus,
  X,
  Palette,
  Tag as TagIcon,
  Loader2,
  Paperclip,
  FolderUp,
  FileText,
  Folder,
} from 'lucide-react';
import { NoteColor } from '@/types/note';
import { toast } from 'sonner';
import * as api from '@/lib/api';
import { ApiError } from '@/lib/api-error';
import { insertMediaMarkdown } from '@/lib/note-media';
import { cn } from '@/lib/utils';
import { useNotes } from '@/hooks/useNotes';
import { dragHasFiles, filesFromDrop } from '@/lib/drop-files';
import { imagesFromClipboard } from '@/lib/clipboard';
import { db } from '@/offline/db';

function formatFileSize(bytes: number): string {
  if (!bytes || bytes === 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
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

interface PendingImage {
  file: File;
  previewUrl: string;
}

interface NoteInputProps {
  onAddNote: (content: string, title?: string, color?: NoteColor, tags?: string[]) => void;
  isSubmitting?: boolean;
  compact?: boolean;
  className?: string;
}

export function NoteInput({ onAddNote, isSubmitting = false, compact = false, className }: NoteInputProps) {
  const queryClient = useQueryClient();
  const { createNoteWithFiles } = useNotes();
  const [isExpanded, setIsExpanded] = useState(false);

  const [title, setTitle] = useState('');
  const [content, setContent] = useState('');
  const [color, setColor] = useState<NoteColor>('white');
  const [tagsText, setTagsText] = useState('');
  const [showColorPicker, setShowColorPicker] = useState(false);
  const [showTagsInput, setShowTagsInput] = useState(false);
  const [mounted, setMounted] = useState(false);

  const imageInputRef = useRef<HTMLInputElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const folderInputRef = useRef<HTMLInputElement>(null);
  const tagsInputRef = useRef<HTMLInputElement>(null);

  const [savingMedia, setSavingMedia] = useState(false);
  const [pendingImages, setPendingImages] = useState<PendingImage[]>([]);
  const [pendingFiles, setPendingFiles] = useState<{ file: File; path?: string }[]>([]);
  const [dragOver, setDragOver] = useState(false);
  const dragDepth = useRef(0);
  const submittingRef = useRef(false);

  const revokePendingImages = (items: PendingImage[]) => {
    items.forEach((item) => URL.revokeObjectURL(item.previewUrl));
  };

  useEffect(() => {
    return () => {
      pendingImages.forEach((item) => URL.revokeObjectURL(item.previewUrl));
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const addPendingImages = (files: File[]) => {
    const imgs = files.filter((f) => f.type.startsWith('image/'));
    if (imgs.length === 0) return;
    const next = imgs.map((file) => ({
      file,
      previewUrl: URL.createObjectURL(file),
    }));
    setPendingImages((prev) => [...prev, ...next]);
    setIsExpanded(true);
  };

  const removePendingImage = (index: number) => {
    setPendingImages((prev) => {
      const target = prev[index];
      if (target) URL.revokeObjectURL(target.previewUrl);
      return prev.filter((_, i) => i !== index);
    });
  };

  const addDroppedFiles = async (data: DataTransfer) => {
    const dropped = await filesFromDrop(data);
    if (dropped.length === 0) return;
    const imgs = dropped.filter((d) => d.file.type.startsWith('image/') && !d.path?.includes('/'));
    const others = dropped.filter((d) => !d.file.type.startsWith('image/') || d.path?.includes('/'));
    if (imgs.length > 0) addPendingImages(imgs.map((d) => d.file));
    if (others.length > 0) {
      setPendingFiles((prev) => [...prev, ...others]);
      setIsExpanded(true);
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
    void addDroppedFiles(e.dataTransfer);
  };

  const handleImageInputChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(e.target.files ?? []);
    e.target.value = '';
    if (files.length === 0) return;
    addPendingImages(files);
  };

  const handleFileInputChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(e.target.files ?? []);
    e.target.value = '';
    if (files.length === 0) return;
    setPendingFiles((prev) => [...prev, ...files.map((file) => ({ file, path: file.name }))]);
    setIsExpanded(true);
  };

  const handleFolderInputChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(e.target.files ?? []);
    e.target.value = '';
    if (files.length === 0) return;
    const newItems = files.map((file) => ({
      file,
      path: (file as any).webkitRelativePath || file.name,
    }));
    setPendingFiles((prev) => [...prev, ...newItems]);
    setIsExpanded(true);
  };

  const removePendingFile = (index: number) => {
    setPendingFiles((prev) => prev.filter((_, i) => i !== index));
  };

  const handleClose = () => {
    setTitle('');
    setContent('');
    setColor('white');
    setTagsText('');
    setShowColorPicker(false);
    setShowTagsInput(false);
    revokePendingImages(pendingImages);
    setPendingImages([]);
    setPendingFiles([]);
    setIsExpanded(false);
  };

  const hasContent = Boolean(
    title.trim() || content.trim() || pendingImages.length > 0 || pendingFiles.length > 0,
  );

  const handleSubmit = async () => {
    if (submittingRef.current || isSubmitting || savingMedia) return;
    if (!hasContent) {
      handleClose();
      return;
    }

    submittingRef.current = true;
    const cleanTitle = title.trim() || undefined;
    const cleanContent = content.trim();
    const tags = tagsText
      .split(',')
      .map((t) => t.trim().replace(/^#/, ''))
      .filter(Boolean);

    if (pendingImages.length > 0) {
      setSavingMedia(true);
      let createdNote: any = null;
      try {
        createdNote = await api.createNote({
          title: cleanTitle ?? null,
          content: cleanContent,
          color,
          tags,
        });
        let nextContent = createdNote.content || cleanContent;
        for (const item of pendingImages) {
          const { id: mediaId } = await api.uploadNoteMedia(createdNote.id, item.file);
          nextContent = insertMediaMarkdown(nextContent, mediaId);
        }
        const updatedNote = await api.updateNote(createdNote.id, { content: nextContent });

        let uploadedFiles: any[] = [];
        if (pendingFiles.length > 0) {
          const res = await api.uploadNoteFiles(
            createdNote.id,
            pendingFiles.map((p) => p.file),
            pendingFiles.map((p) => p.path),
          );
          uploadedFiles = res.files ?? [];
        }

        // Write straight into local IndexedDB so the new photo note shows up immediately
        await db.notes.put({
          id: updatedNote.id,
          title: updatedNote.title ?? null,
          content: updatedNote.content ?? nextContent,
          color: updatedNote.color || color,
          tags: updatedNote.tags ?? tags,
          pinned: Boolean(updatedNote.pinned),
          position: updatedNote.position ?? 0,
          createdAt: updatedNote.createdAt || new Date().toISOString(),
          updatedAt: updatedNote.updatedAt || new Date().toISOString(),
          syncStatus: 'synced',
          isDeleted: false,
          files: uploadedFiles,
          share: null,
        });

        void queryClient.invalidateQueries({ queryKey: ['notes'] });
        toast.success(pendingImages.length > 1 ? `Saved note with ${pendingImages.length} images` : 'Note saved with image');
        handleClose();
      } catch (err) {
        if (createdNote?.id) api.deleteNote(createdNote.id).catch(() => {});
        toast.error(
          err instanceof ApiError ? err.message : `Failed to upload image: ${err instanceof Error ? err.message : String(err)}`,
        );
      } finally {
        setSavingMedia(false);
        submittingRef.current = false;
      }
      return;
    }

    if (pendingFiles.length > 0) {
      setSavingMedia(true);
      try {
        await createNoteWithFiles({
          title: cleanTitle,
          content: cleanContent || undefined,
          color,
          tags,
          files: pendingFiles.map((p) => p.file),
          paths: pendingFiles.map((p) => p.path),
        });
        handleClose();
      } catch (e) {
        toast.error(e instanceof ApiError ? e.message : `Failed to upload files: ${e instanceof Error ? e.message : String(e)}`);
      } finally {
        setSavingMedia(false);
        submittingRef.current = false;
      }
      return;
    }

    onAddNote(cleanContent, cleanTitle, color, tags);
    handleClose();
    queueMicrotask(() => {
      submittingRef.current = false;
    });
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      void handleSubmit();
    }
  };

  useEffect(() => {
    if (!isExpanded) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        handleClose();
      }
    };
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isExpanded]);

  useEffect(() => {
    setMounted(true);
  }, []);

  useEffect(() => {
    if (!isExpanded) return;
    const prev = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    return () => {
      document.body.style.overflow = prev;
    };
  }, [isExpanded]);

  return (
    <>
      <input
        ref={imageInputRef}
        type="file"
        accept="image/*"
        multiple
        className="sr-only"
        tabIndex={-1}
        onChange={handleImageInputChange}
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

      {!isExpanded ? (
        <div className={cn('w-full', className)}>
          <div
            onClick={() => setIsExpanded(true)}
            onDragEnter={onFileDragEnter}
            onDragOver={onFileDragOver}
            onDragLeave={onFileDragLeave}
            onDrop={onFileDrop}
            className={cn(
              'w-full bg-card rounded-2xl border border-border/60 transition-all duration-200 cursor-text flex items-center justify-between shadow-note hover:shadow-note-hover hover:border-border',
              compact ? 'px-4 py-3 gap-3' : 'px-4 py-3.5 gap-3',
              dragOver && 'border-primary ring-2 ring-primary/40',
            )}
          >
            <div className="flex items-center gap-3 min-w-0">
              <div className="w-8 h-8 rounded-xl bg-primary/12 text-primary flex items-center justify-center shrink-0">
                <Plus className="w-4 h-4" />
              </div>
              <span className="text-[15px] text-muted-foreground truncate">
                Take a note...
              </span>
            </div>

            <div className="flex items-center gap-0.5 shrink-0">
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  imageInputRef.current?.click();
                }}
                className="p-2 rounded-xl text-muted-foreground hover:text-foreground hover:bg-secondary transition-colors"
                title="New note with image"
              >
                <Image className="w-4 h-4" />
              </button>
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  fileInputRef.current?.click();
                }}
                className="p-2 rounded-xl text-muted-foreground hover:text-foreground hover:bg-secondary transition-colors"
                title="Attach file"
              >
                <Paperclip className="w-4 h-4" />
              </button>
            </div>
          </div>
        </div>
      ) : (
        <>
          <div className={cn('w-full', compact ? 'max-w-none' : 'max-w-2xl mx-auto')} />

          {mounted &&
            createPortal(
              <div
                className="fixed inset-0 z-[120] flex items-start justify-center overflow-y-auto p-4 sm:items-center sm:p-6 animate-in fade-in duration-150"
                onClick={() => {
                  if (hasContent) {
                    void handleSubmit();
                  } else {
                    handleClose();
                  }
                }}
              >
                <div className="absolute inset-0 bg-black/50 backdrop-blur-[2px]" />

                <div
                  className={cn(
                    colorClasses[color],
                    'relative my-6 w-full max-w-xl max-h-[min(90vh,44rem)] overflow-y-auto rounded-3xl border p-5 sm:p-6 shadow-2xl ring-1 ring-foreground/10 animate-in zoom-in-95 duration-150',
                    dragOver ? 'border-primary ring-2 ring-primary/40' : 'border-border/70',
                  )}
                  onClick={(e) => e.stopPropagation()}
                  onDragEnter={onFileDragEnter}
                  onDragOver={onFileDragOver}
                  onDragLeave={onFileDragLeave}
                  onDrop={onFileDrop}
                >
                  <button
                    type="button"
                    onClick={handleClose}
                    className="absolute top-4 right-4 p-2 rounded-xl hover:bg-foreground/8 transition-colors z-10"
                    title="Close"
                  >
                    <X className="w-4 h-4 text-muted-foreground" />
                  </button>

                  {dragOver && (
                    <p className="mb-2 text-sm font-medium text-primary">Drop files or images to attach</p>
                  )}

                  {/* Image previews */}
                  {pendingImages.length > 0 && (
                    <div className="flex flex-wrap gap-2 mb-3 pr-8">
                      {pendingImages.map((img, idx) => (
                        <div
                          key={img.previewUrl}
                          className="relative group w-24 h-24 rounded-xl overflow-hidden border border-border/50 bg-muted/30"
                        >
                          <img
                            src={img.previewUrl}
                            alt={img.file.name}
                            className="w-full h-full object-cover"
                          />
                          <button
                            type="button"
                            onClick={() => removePendingImage(idx)}
                            className="absolute top-1 right-1 p-1 rounded-full bg-black/65 text-white hover:bg-black/80 transition-colors"
                            title="Remove image"
                          >
                            <X className="w-3 h-3" />
                          </button>
                        </div>
                      ))}
                    </div>
                  )}

                  {/* Optional Title */}
                  <input
                    type="text"
                    value={title}
                    onChange={(e) => setTitle(e.target.value)}
                    onKeyDown={handleKeyDown}
                    placeholder="Title"
                    className="w-full bg-transparent text-lg font-semibold text-foreground placeholder:text-muted-foreground/60 focus:outline-none pr-8 mb-2"
                  />

                  {/* Body */}
                  <textarea
                    value={content}
                    onChange={(e) => setContent(e.target.value)}
                    onKeyDown={handleKeyDown}
                    onPaste={(e) => {
                      const images = imagesFromClipboard(e.clipboardData);
                      if (images.length === 0) return;
                      e.preventDefault();
                      addPendingImages(images);
                    }}
                    placeholder="Take a note..."
                    rows={5}
                    autoFocus
                    className="w-full bg-transparent text-foreground/85 placeholder:text-muted-foreground/60 focus:outline-none resize-none text-[15px] leading-relaxed"
                  />

                  {/* Pending file attachments */}
                  {pendingFiles.length > 0 && (
                    <div className="mt-3 pt-3 border-t border-border/30">
                      <div className="text-xs font-medium text-muted-foreground mb-2 flex items-center justify-between">
                        <span className="flex items-center gap-1.5">
                          <Paperclip className="w-3.5 h-3.5" />
                          Attachments ({pendingFiles.length})
                        </span>
                        <button
                          type="button"
                          onClick={() => setPendingFiles([])}
                          className="text-[11px] text-muted-foreground hover:text-destructive transition-colors"
                        >
                          Clear
                        </button>
                      </div>
                      <div className="flex flex-wrap gap-1.5 max-h-28 overflow-y-auto">
                        {pendingFiles.map((item, idx) => (
                          <span
                            key={idx}
                            className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-foreground/[0.06] border border-border/40 text-xs text-foreground/90 max-w-[240px] truncate"
                          >
                            {item.path?.includes('/') ? (
                              <Folder className="w-3 h-3 text-amber-500 shrink-0" />
                            ) : (
                              <FileText className="w-3 h-3 text-blue-500 shrink-0" />
                            )}
                            <span className="truncate" title={item.path || item.file.name}>
                              {item.path || item.file.name}
                            </span>
                            <span className="text-[10px] text-muted-foreground shrink-0">
                              ({formatFileSize(item.file.size)})
                            </span>
                            <button
                              type="button"
                              onClick={() => removePendingFile(idx)}
                              className="hover:text-destructive ml-0.5 shrink-0"
                            >
                              <X className="w-3 h-3" />
                            </button>
                          </span>
                        ))}
                      </div>
                    </div>
                  )}

                  {/* Tags input (toggled by Tag button) */}
                  {(showTagsInput || tagsText.length > 0) && (
                    <input
                      ref={tagsInputRef}
                      type="text"
                      placeholder="Tags (comma-separated)"
                      value={tagsText}
                      onChange={(e) => setTagsText(e.target.value)}
                      onKeyDown={handleKeyDown}
                      className="w-full mt-3 text-sm bg-transparent border-t border-border/25 pt-2.5 text-foreground placeholder:text-muted-foreground/50 focus:outline-none"
                    />
                  )}

                  {/* Color swatches (toggled by Palette button) */}
                  {showColorPicker && (
                    <div className="mt-3 pt-2.5 border-t border-border/25 flex items-center gap-2">
                      {colorOptions.map((option) => (
                        <button
                          type="button"
                          key={option.color}
                          onClick={() => {
                            setColor(option.color);
                            setShowColorPicker(false);
                          }}
                          className={`
                            w-7 h-7 rounded-full ${option.className}
                            border-2 transition-transform hover:scale-110
                            ${color === option.color ? 'border-primary' : 'border-border/70'}
                          `}
                          title={option.label}
                        />
                      ))}
                    </div>
                  )}

                  {/* Clean bottom toolbar */}
                  <div className="flex items-center justify-between mt-4 pt-3 border-t border-border/30">
                    <div className="flex items-center gap-0.5">
                      <button
                        type="button"
                        title="Add image"
                        disabled={savingMedia}
                        onClick={() => queueMicrotask(() => imageInputRef.current?.click())}
                        className="p-2 rounded-xl hover:bg-foreground/8 transition-colors text-muted-foreground hover:text-foreground disabled:opacity-50"
                      >
                        <Image className="w-4 h-4" />
                      </button>
                      <button
                        type="button"
                        title="Color"
                        onClick={() => setShowColorPicker((v) => !v)}
                        className={`p-2 rounded-xl hover:bg-foreground/8 transition-colors ${
                          showColorPicker ? 'bg-foreground/8 text-foreground' : 'text-muted-foreground hover:text-foreground'
                        }`}
                      >
                        <Palette className="w-4 h-4" />
                      </button>
                      <button
                        type="button"
                        title="Add tags"
                        onClick={() => {
                          setShowTagsInput((v) => !v);
                          requestAnimationFrame(() => tagsInputRef.current?.focus());
                        }}
                        className={`p-2 rounded-xl hover:bg-foreground/8 transition-colors ${
                          showTagsInput || tagsText ? 'bg-foreground/8 text-foreground' : 'text-muted-foreground hover:text-foreground'
                        }`}
                      >
                        <TagIcon className="w-4 h-4" />
                      </button>
                      <button
                        type="button"
                        title="Attach file"
                        disabled={savingMedia}
                        onClick={() => fileInputRef.current?.click()}
                        className="p-2 rounded-xl hover:bg-foreground/8 transition-colors text-muted-foreground hover:text-foreground disabled:opacity-50"
                      >
                        <Paperclip className="w-4 h-4" />
                      </button>
                      <button
                        type="button"
                        title="Attach folder"
                        disabled={savingMedia}
                        onClick={() => folderInputRef.current?.click()}
                        className="p-2 rounded-xl hover:bg-foreground/8 transition-colors text-muted-foreground hover:text-foreground disabled:opacity-50"
                      >
                        <FolderUp className="w-4 h-4" />
                      </button>
                    </div>

                    <button
                      type="button"
                      onClick={() => void handleSubmit()}
                      disabled={isSubmitting || savingMedia}
                      className="px-5 py-1.5 text-sm font-medium rounded-xl bg-primary text-primary-foreground hover:bg-primary/90 transition-all duration-150 shadow-sm disabled:opacity-50 disabled:pointer-events-none flex items-center gap-1.5"
                    >
                      {savingMedia ? <Loader2 className="w-4 h-4 animate-spin" /> : null}
                      Done
                    </button>
                  </div>
                </div>
              </div>,
              document.body,
            )}
        </>
      )}
    </>
  );
}
