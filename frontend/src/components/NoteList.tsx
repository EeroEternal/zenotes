import { useEffect, useRef, useState } from "react";
import { Search, X } from "lucide-react";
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
    searchQuery,
    setSearchQuery,
    pagination,
    page,
    setPage,
    isAddingNote,
  } = useNotes();

  const [searchDraft, setSearchDraft] = useState(searchQuery);
  const debounceRef = useRef<number>();
  const searchInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    setSearchDraft(searchQuery);
  }, [searchQuery]);

  useEffect(() => {
    return () => {
      if (debounceRef.current) window.clearTimeout(debounceRef.current);
    };
  }, []);

  // Press "/" outside inputs to jump straight into search
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "/" || e.metaKey || e.ctrlKey || e.altKey) return;
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.isContentEditable)
      ) {
        return;
      }
      e.preventDefault();
      searchInputRef.current?.focus();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const commitSearch = (value: string) => {
    setSearchDraft(value);
    if (debounceRef.current) window.clearTimeout(debounceRef.current);
    debounceRef.current = window.setTimeout(() => {
      setSearchQuery(value);
    }, 160);
  };

  const clearSearch = () => {
    setSearchDraft("");
    if (debounceRef.current) window.clearTimeout(debounceRef.current);
    setSearchQuery("");
  };

  const handleNoteClick = (note: Note) => {
    navigate(`/note/${note.id}`);
  };

  const handleColorChange = (id: string, color: NoteColor) => {
    updateNote(id, { color });
  };

  const hasActiveFilter = Boolean(searchQuery.trim() || selectedTag);

  return (
    <div className="max-w-6xl mx-auto px-4 sm:px-6 py-5 space-y-5">
      {/* Unified, flush-aligned Take a note + Search bar */}
      <div className="flex flex-col sm:flex-row items-stretch gap-2.5">
        <NoteInput
          onAddNote={addNote}
          isSubmitting={isAddingNote}
          className="flex-1 min-w-0"
        />

        <div className="relative sm:w-72 md:w-80 shrink-0 flex items-center h-11 sm:h-12 rounded-2xl border border-border/60 bg-card shadow-sm transition-colors duration-150 hover:border-border focus-within:border-primary/50 focus-within:ring-2 focus-within:ring-primary/15">
          <Search className="absolute left-3.5 w-4 h-4 text-muted-foreground pointer-events-none" />
          <input
            ref={searchInputRef}
            type="text"
            value={searchDraft}
            onChange={(e) => commitSearch(e.target.value)}
            placeholder="Search notes..."
            autoComplete="off"
            spellCheck={false}
            className="w-full h-full pl-10 pr-9 bg-transparent text-sm text-foreground caret-primary placeholder:text-muted-foreground focus:outline-none"
            style={{
              color: "hsl(var(--foreground))",
              WebkitTextFillColor: "hsl(var(--foreground))",
            }}
          />
          {searchDraft.length > 0 ? (
            <button
              type="button"
              onClick={clearSearch}
              className="absolute right-2.5 p-1 rounded-lg hover:bg-secondary transition-colors"
              title="Clear search"
            >
              <X className="w-3.5 h-3.5 text-muted-foreground" />
            </button>
          ) : (
            <kbd className="hidden sm:inline-flex items-center justify-center absolute right-3 px-1.5 h-5 text-[11px] font-mono text-muted-foreground/60 border border-border/60 rounded-md pointer-events-none">
              /
            </kbd>
          )}
        </div>
      </div>

      {/* Flush-aligned single-row tag pills */}
      {allTags.length > 0 && (
        <div className="flex items-center gap-1.5 overflow-x-auto pb-0.5 no-scrollbar">
          <button
            type="button"
            onClick={() => setSelectedTag(null)}
            className={
              `px-3 py-1 rounded-lg text-xs font-medium transition-colors shrink-0 ` +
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
                `px-3 py-1 rounded-lg text-xs font-medium transition-colors shrink-0 ` +
                (selectedTag === t
                  ? "bg-primary text-primary-foreground"
                  : "bg-secondary/80 hover:bg-secondary text-foreground/80")
              }
            >
              #{t}
            </button>
          ))}
        </div>
      )}

      <NotesGrid
        pinnedNotes={pinnedNotes}
        unpinnedNotes={unpinnedNotes}
        hasActiveFilter={hasActiveFilter}
        onClearFilters={() => {
          clearSearch();
          setSelectedTag(null);
        }}
        onNoteClick={handleNoteClick}
        onTogglePin={togglePin}
        onColorChange={handleColorChange}
        onDelete={deleteNote}
        onMove={moveNote}
        onTagClick={(tag) => setSelectedTag((cur) => (cur === tag ? null : tag))}
      />

      {pagination.totalPages > 1 && (
        <div className="flex flex-col items-center gap-2 pt-4 pb-6">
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
