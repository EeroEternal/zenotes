import { Outlet, useLocation } from "react-router-dom";
import { Header } from "./Header";
import { NoteList } from "./NoteList";
import { AgentPublicHome } from "./AgentPublicHome";
import { useNotes } from "@/hooks/useNotes";

export function ResponsiveLayout() {
  const { pathname } = useLocation();
  const isNoteRoute = pathname.startsWith("/note/");
  const { exportAllToDirectory, isExporting, isAuthenticated } = useNotes();

  return (
    <div className="min-h-screen bg-background flex flex-col">
      <Header
        onExportDirectory={exportAllToDirectory}
        isExportingDirectory={isExporting}
      />
      <main className="flex-1 flex overflow-hidden">
        {/* Unauthenticated: show AI Agent Guide on zenotes.site */}
        {!isNoteRoute && !isAuthenticated && (
          <div className="w-full h-full overflow-auto">
            <AgentPublicHome onSignInClick={() => window.dispatchEvent(new CustomEvent("open-auth-modal"))} />
          </div>
        )}
        {/* Authenticated note workspace */}
        {!isNoteRoute && isAuthenticated && (
          <div className="w-full h-full overflow-auto">
            <NoteList />
          </div>
        )}
        {/* Note editor route */}
        {isNoteRoute && (
          <div className="w-full h-full overflow-auto bg-muted/30">
            <Outlet />
          </div>
        )}
      </main>
    </div>
  );
}
