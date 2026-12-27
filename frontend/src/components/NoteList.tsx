import { useNotes } from "@/hooks/useNotes";
import { NotesGrid } from "./NotesGrid";
import { NoteInput } from "./NoteInput";
import { Note, NoteColor } from "@/types/note";
import { useNavigate } from "react-router-dom";
import {
  Pagination,
  PaginationContent,
  PaginationItem,
  PaginationLink,
  PaginationNext,
  PaginationPrevious,
} from "@/components/ui/pagination";

export function NoteList() {
  const navigate = useNavigate();
  const {
    pinnedNotes,
    unpinnedNotes,
    addNote,
    updateNote,
    togglePin,
    deleteNote,
    moveNote,
    allTags,
    selectedTag,
    setSelectedTag,
    pagination,
    page,
    setPage,
    isAddingNote,
  } = useNotes();

  const handleNoteClick = (note: Note) => {
    navigate(`/note/${note.id}`);
  };

  const handleColorChange = (id: string, color: NoteColor) => {
    updateNote(id, { color });
  };

  return (
    <div className="container mx-auto px-3 sm:px-4 py-5 space-y-5">
      <div className="max-w-xl mx-auto">
        <NoteInput onAddNote={addNote} isSubmitting={isAddingNote} />
      </div>

      {allTags.length > 0 && (
        <div className="max-w-7xl mx-auto px-2 sm:px-4">
          <div className="flex items-center gap-1.5 overflow-x-auto pb-1 no-scrollbar">
            <button
              type="button"
              onClick={() => setSelectedTag(null)}
              className={
                `px-3 py-1.5 rounded-full text-xs font-medium transition-colors shrink-0 ` +
                (selectedTag === null
                  ? "bg-primary text-primary-foreground"
                  : "bg-secondary/80 hover:bg-secondary text-foreground/80")
              }
            >
              All
            </button>
            {allTags.map((t) => (
              <button
                type="button"
                key={t}
                onClick={() => setSelectedTag((cur) => (cur === t ? null : t))}
                className={
                  `px-3 py-1.5 rounded-full text-xs font-medium transition-colors shrink-0 ` +
                  (selectedTag === t
                    ? "bg-primary text-primary-foreground"
                    : "bg-secondary/80 hover:bg-secondary text-foreground/80")
                }
              >
                #{t}
              </button>
            ))}
          </div>
        </div>
      )}

      <NotesGrid
        pinnedNotes={pinnedNotes}
        unpinnedNotes={unpinnedNotes}
        onNoteClick={handleNoteClick}
        onTogglePin={togglePin}
        onColorChange={handleColorChange}
        onDelete={deleteNote}
        onMove={moveNote}
        onTagClick={(tag) => setSelectedTag((cur) => (cur === tag ? null : tag))}
      />

      {pagination.totalPages > 1 && (
        <div className="flex flex-col items-center gap-2 mt-6 mb-6">
          <Pagination>
            <PaginationContent>
              <PaginationItem>
                <PaginationPrevious
                  href="#"
                  onClick={(e) => {
                    e.preventDefault();
                    setPage(Math.max(1, page - 1));
                  }}
                  className={page <= 1 ? "pointer-events-none opacity-50" : "cursor-pointer"}
                />
              </PaginationItem>

              {Array.from({ length: Math.min(5, pagination.totalPages) }, (_, i) => {
                let pageNum;
                if (pagination.totalPages <= 5) {
                  pageNum = i + 1;
                } else if (page <= 3) {
                  pageNum = i + 1;
                } else if (page >= pagination.totalPages - 2) {
                  pageNum = pagination.totalPages - 4 + i;
                } else {
                  pageNum = page - 2 + i;
                }

                return (
                  <PaginationItem key={pageNum}>
                    <PaginationLink
                      href="#"
                      onClick={(e) => {
                        e.preventDefault();
                        setPage(pageNum);
                      }}
                      isActive={page === pageNum}
                      className="cursor-pointer"
                    >
                      {pageNum}
                    </PaginationLink>
                  </PaginationItem>
                );
              })}

              <PaginationItem>
                <PaginationNext
                  href="#"
                  onClick={(e) => {
                    e.preventDefault();
                    setPage(Math.min(pagination.totalPages, page + 1));
                  }}
                  className={page >= pagination.totalPages ? "pointer-events-none opacity-50" : "cursor-pointer"}
                />
              </PaginationItem>
            </PaginationContent>
          </Pagination>
          <span className="text-xs text-muted-foreground">
            Page {page} of {pagination.totalPages} ({pagination.total} notes)
          </span>
        </div>
      )}
    </div>
  );
}
