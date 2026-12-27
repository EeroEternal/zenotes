import { useState } from 'react';
import { useSortable } from '@dnd-kit/sortable';
import { CSS } from '@dnd-kit/utilities';
import { Note, NoteColor } from '@/types/note';
import { Pin, Palette, Trash2, Share2 } from 'lucide-react';
import { cardPreviewContent } from '@/lib/card-preview';
import { ShareDialog } from './ShareDialog';
import { NoteCardContent } from './NoteCardContent';

interface SortableNoteCardProps {
  note: Note;
  onClick: () => void;
  onTogglePin: () => void;
  onColorChange?: (color: NoteColor) => void;
  onDelete?: () => void;
  onTagClick?: (tag: string) => void;
  isDragging?: boolean;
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

export function SortableNoteCard({
  note,
  onClick,
  onTogglePin,
  onColorChange,
  onDelete,
  onTagClick,
}: SortableNoteCardProps) {
  const [shareDialogOpen, setShareDialogOpen] = useState(false);
  const [showColorMenu, setShowColorMenu] = useState(false);

  const {
    attributes,
    listeners,
    setNodeRef,
    transform,
    transition,
    isDragging,
  } = useSortable({ id: note.id });

  const style = {
    transform: isDragging ? CSS.Transform.toString(transform) : undefined,
    transition: isDragging ? transition : undefined,
    zIndex: isDragging ? 50 : undefined,
  };

  const raw = cardPreviewContent(String(note.content ?? ''));

  return (
    <>
      <div
        ref={setNodeRef}
        style={style}
        onMouseLeave={() => setShowColorMenu(false)}
        className={`
          masonry-item group relative rounded-2xl cursor-pointer
          border border-border/50 hover:border-border
          hover:-translate-y-0.5 transition-all duration-200 touch-manipulation
          ${colorClasses[note.color]}
          shadow-note hover:shadow-note-hover
          overflow-hidden h-fit
          ${isDragging ? 'shadow-note-active opacity-90 z-50' : ''}
        `}
      >
        {/* Pin indicator (click to unpin) */}
        {note.pinned && (
          <button
            type="button"
            onPointerDown={(e) => e.stopPropagation()}
            onClick={(e) => {
              e.stopPropagation();
              onTogglePin();
            }}
            title="Unpin"
            className="absolute top-2.5 right-2.5 z-20 w-6 h-6 bg-primary rounded-full flex items-center justify-center shadow-sm hover:scale-110 active:scale-95 transition-transform cursor-pointer"
          >
            <Pin className="w-3 h-3 text-primary-foreground fill-current" />
          </button>
        )}

        {/* Content - clickable area */}
        <div
          className="p-4 pb-10 cursor-pointer"
          {...attributes}
          {...listeners}
          onClick={onClick}
        >
          <NoteCardContent note={note} text={raw} onTagClick={onTagClick} />
        </div>

        {/* Inline color swatch bar when palette button is toggled */}
        {showColorMenu && onColorChange && (
          <div
            onPointerDown={(e) => e.stopPropagation()}
            onClick={(e) => e.stopPropagation()}
            className="absolute bottom-10 left-2 right-2 z-20 bg-popover/95 backdrop-blur-sm border border-border shadow-md rounded-xl p-1.5 flex items-center justify-center gap-1.5"
          >
            {colorOptions.map((option) => (
              <button
                key={option.color}
                type="button"
                title={option.label}
                onClick={() => {
                  onColorChange(option.color);
                  setShowColorMenu(false);
                }}
                className={`w-5 h-5 rounded-full ${option.className} border transition-transform hover:scale-110 ${
                  note.color === option.color ? 'border-primary ring-1 ring-primary' : 'border-border'
                }`}
              />
            ))}
          </div>
        )}

        {/* Bottom quick actions: visible on touch/mobile, hover-revealed on desktop */}
        <div
          onPointerDown={(e) => e.stopPropagation()}
          className={`
            absolute bottom-1.5 left-2 right-2 z-10 flex items-center gap-0.5
            transition-opacity duration-200
            ${showColorMenu ? 'opacity-100' : 'opacity-100 sm:opacity-0 sm:group-hover:opacity-100'}
          `}
        >
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onTogglePin();
            }}
            className={`
              p-1.5 rounded-lg hover:bg-foreground/8 transition-colors
              ${note.pinned ? 'text-primary' : 'text-muted-foreground'}
            `}
            title={note.pinned ? 'Unpin' : 'Pin'}
          >
            <Pin className={`w-3.5 h-3.5 ${note.pinned ? 'fill-current' : ''}`} />
          </button>
          {onColorChange && (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                setShowColorMenu((v) => !v);
              }}
              className={`p-1.5 rounded-lg hover:bg-foreground/8 transition-colors ${
                showColorMenu ? 'bg-foreground/8 text-foreground' : 'text-muted-foreground'
              }`}
              title="Change color"
            >
              <Palette className="w-3.5 h-3.5" />
            </button>
          )}
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              setShareDialogOpen(true);
            }}
            className={`
              p-1.5 rounded-lg hover:bg-foreground/8 transition-colors
              ${note.share?.isPublic ? 'text-primary' : 'text-muted-foreground'}
            `}
            title="Share"
          >
            <Share2 className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              if (window.confirm('Delete this note?')) {
                onDelete?.();
              }
            }}
            className="p-1.5 rounded-lg text-muted-foreground hover:bg-destructive/10 hover:text-destructive transition-colors ml-auto"
            title="Delete"
          >
            <Trash2 className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      <ShareDialog
        note={note}
        open={shareDialogOpen}
        onOpenChange={setShareDialogOpen}
      />
    </>
  );
}
