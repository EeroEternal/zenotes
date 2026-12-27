import { useState } from 'react';
import { Note, NoteColor } from '@/types/note';
import { Pin, Share2 } from 'lucide-react';
import { cardPreviewContent } from '@/lib/card-preview';
import { ShareDialog } from './ShareDialog';
import { NoteCardContent } from './NoteCardContent';

interface NoteCardProps {
  note: Note;
  onClick: () => void;
  onTogglePin: () => void;
  onTagClick?: (tag: string) => void;
}

const colorClasses: Record<NoteColor, string> = {
  white: 'bg-note-default',
  yellow: 'bg-note-cream',
  green: 'bg-note-mint',
  blue: 'bg-note-sky',
  pink: 'bg-note-rose',
  purple: 'bg-note-lavender',
};

export function NoteCard({ note, onClick, onTogglePin, onTagClick }: NoteCardProps) {
  const [shareDialogOpen, setShareDialogOpen] = useState(false);
  const raw = String(note.content ?? '');
  const preview = cardPreviewContent(raw);

  return (
    <>
      <div
        className={`
          masonry-item group relative rounded-2xl cursor-pointer
          border border-border/50 hover:border-border
          hover:-translate-y-0.5 transition-all duration-200
          ${colorClasses[note.color]}
          shadow-note hover:shadow-note-hover
          overflow-hidden h-fit
        `}
        onClick={onClick}
      >
        {note.pinned && (
          <button
            type="button"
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

        <div className="p-4 pb-10">
          <NoteCardContent note={note} text={preview} onTagClick={onTagClick} />
        </div>

        <div
          className="
            absolute bottom-1.5 left-2 right-2 z-10 flex items-center gap-0.5
            opacity-0 group-hover:opacity-100 transition-opacity duration-200
          "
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
