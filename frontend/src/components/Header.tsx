import { NotebookPen, Settings, LogOut, User, Search, X, Smartphone, FolderDown } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import * as api from "@/lib/api";
import { ApiError } from "@/lib/api-error";
import { clearAllLocalData } from "@/offline/db";
import { toast } from "sonner";

const ARGON2_TOAST =
  "This account uses a legacy Argon2 password. In the worker folder run: node scripts/d1-set-password-sha256.mjs USERNAME NEW_PASSWORD, then run the printed wrangler d1 execute command, and sign in with the new password.";

function toastAuthError(err: unknown, fallback: string) {
  if (err instanceof ApiError) {
    const m = err.message.trim();
    toast.error(m === "argon2_unavailable" ? ARGON2_TOAST : err.message);
    return;
  }
  toast.error(fallback);
}

interface HeaderProps {
  onExportDirectory?: () => void;
  isExportingDirectory?: boolean;
  searchQuery?: string;
  onSearchChange?: (query: string) => void;
}

export function Header({
  onExportDirectory,
  isExportingDirectory,
  searchQuery,
  onSearchChange,
}: HeaderProps) {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const [loginOpen, setLoginOpen] = useState(false);
  const [authTab, setAuthTab] = useState<"login" | "register">("login");
  const [isSearchFocused, setIsSearchFocused] = useState(false);
  const [searchDraft, setSearchDraft] = useState(searchQuery ?? "");
  const searchDebounceRef = useRef<number>();

  useEffect(() => {
    const handleOpenAuth = () => {
      setAuthTab("login");
      setLoginOpen(true);
    };
    window.addEventListener("open-auth-modal", handleOpenAuth);
    return () => window.removeEventListener("open-auth-modal", handleOpenAuth);
  }, []);

  useEffect(() => {
    setSearchDraft(searchQuery ?? "");
  }, [searchQuery]);

  useEffect(() => {
    return () => {
      if (searchDebounceRef.current) window.clearTimeout(searchDebounceRef.current);
    };
  }, []);

  const commitSearch = (value: string) => {
    setSearchDraft(value);
    if (searchDebounceRef.current) window.clearTimeout(searchDebounceRef.current);
    searchDebounceRef.current = window.setTimeout(() => {
      onSearchChange?.(value);
    }, 180);
  };

  const clearSearch = () => {
    setSearchDraft("");
    if (searchDebounceRef.current) window.clearTimeout(searchDebounceRef.current);
    onSearchChange?.("");
  };

  const [loginUser, setLoginUser] = useState("");
  const [loginPass, setLoginPass] = useState("");
  const [regEmail, setRegEmail] = useState("");
  const [installPrompt, setInstallPrompt] = useState<BeforeInstallPromptEvent | null>(null);

  useEffect(() => {
    const handler = (e: BeforeInstallPromptEvent) => {
      e.preventDefault();
      setInstallPrompt(e);
    };
    window.addEventListener("beforeinstallprompt", handler as EventListener);
    return () => window.removeEventListener("beforeinstallprompt", handler as EventListener);
  }, []);

  const isStandalone =
    typeof window !== "undefined" && window.matchMedia("(display-mode: standalone)").matches;

  const meQuery = useQuery({
    queryKey: ["auth", "me"],
    queryFn: api.fetchAuthMe,
    staleTime: 5 * 60_000,
    retry: 1,
    refetchOnWindowFocus: false,
    placeholderData: (prev) => prev,
  });

  const finishSignIn = useCallback(
    (msg: string, reset: () => void) => {
      setLoginOpen(false);
      reset();
      toast.success(msg);
      void (async () => {
        await clearAllLocalData().catch(() => {});
        await queryClient.invalidateQueries({ queryKey: ["auth", "me"] }).catch(() => {});
        await queryClient.invalidateQueries({ queryKey: ["notes"] }).catch(() => {});
      })();
    },
    [queryClient],
  );

  const loginMut = useMutation({
    mutationFn: () => api.login(loginUser.trim(), loginPass),
    onSuccess: () => finishSignIn("Signed in", () => setLoginPass("")),
    onError: (err) => toastAuthError(err, "Sign-in failed"),
  });

  const registerMut = useMutation({
    mutationFn: () =>
      api.register({
        username: loginUser.trim(),
        email: regEmail.trim(),
        password: loginPass,
      }),
    onSuccess: () =>
      finishSignIn("Registered and signed in", () => {
        setLoginPass("");
        setRegEmail("");
      }),
    onError: (err) => toastAuthError(err, "Registration failed"),
  });

  const logoutMut = useMutation({
    mutationFn: api.logout,
    onSettled: async () => {
      queryClient.setQueryData(["auth", "me"], null);
      await clearAllLocalData().catch(() => {});
      await queryClient.invalidateQueries({ queryKey: ["auth", "me"] });
      await queryClient.invalidateQueries({ queryKey: ["notes"] });
      toast.success("Signed out");
    },
  });

  const me = meQuery.data;
  const isSignedIn = Boolean(me) || (!api.isSignedOut() && Boolean(api.getAuthToken()));
  const displayName = me?.username ?? "Not signed in";
  const displayEmail = me?.email ?? "Sign in to sync your notes";
  const initial = me?.username?.trim().charAt(0).toUpperCase() ?? "?";

  const handleAuthSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (authTab === "login") {
      if (!loginMut.isPending && loginUser.trim() && loginPass) loginMut.mutate();
    } else {
      if (!registerMut.isPending && loginUser.trim() && loginPass && regEmail.includes("@")) {
        registerMut.mutate();
      }
    }
  };

  return (
    <header className="sticky top-0 z-40 glass-effect border-b border-border/40">
      <div className="container mx-auto px-4 sm:px-6 h-14 sm:h-16 flex items-center justify-between gap-3">
        {/* Brand */}
        <button
          type="button"
          onClick={() => navigate("/")}
          className="flex items-center gap-2.5 shrink-0 text-left focus:outline-none group"
        >
          <div className="w-9 h-9 rounded-xl bg-gradient-to-br from-primary to-accent flex items-center justify-center shadow-sm group-hover:shadow transition-shadow">
            <NotebookPen className="w-4.5 h-4.5 text-primary-foreground" />
          </div>
          <span className="text-lg sm:text-xl font-display text-foreground tracking-tight hidden sm:inline">
            Zenotes
          </span>
        </button>

        {/* Responsive Search Pill (works on both mobile and desktop) */}
        {isSignedIn && (
          <div className="flex-1 max-w-xl mx-auto">
            <div
              className={`
                relative w-full flex items-center rounded-full border transition-all duration-200
                ${
                  isSearchFocused
                    ? "bg-card shadow-sm border-border"
                    : "bg-secondary/75 border-transparent hover:bg-secondary"
                }
              `}
            >
              <Search
                className={`absolute left-3.5 w-4 h-4 transition-colors duration-200 ${
                  isSearchFocused ? "text-primary" : "text-muted-foreground"
                }`}
              />
              <input
                type="text"
                value={searchDraft}
                onChange={(e) => commitSearch(e.target.value)}
                onFocus={() => setIsSearchFocused(true)}
                onBlur={() => setIsSearchFocused(false)}
                placeholder="Search notes..."
                autoComplete="off"
                spellCheck={false}
                className="w-full py-2 pl-10 pr-9 bg-transparent text-sm text-foreground caret-primary placeholder:text-muted-foreground focus:outline-none"
                style={{ color: "hsl(var(--foreground))", WebkitTextFillColor: "hsl(var(--foreground))" }}
              />
              {searchDraft.length > 0 && (
                <button
                  type="button"
                  onClick={clearSearch}
                  className="absolute right-2.5 p-1 rounded-full hover:bg-foreground/8 transition-colors"
                  title="Clear search"
                >
                  <X className="w-3.5 h-3.5 text-muted-foreground" />
                </button>
              )}
            </div>
          </div>
        )}

        {/* Right Controls */}
        <div className="flex items-center gap-2 shrink-0">
          {installPrompt && !isStandalone && (
            <Button
              variant="outline"
              size="sm"
              onClick={async () => {
                await installPrompt.prompt();
                const { outcome } = await installPrompt.userChoice;
                if (outcome === "accepted") setInstallPrompt(null);
              }}
              className="hidden sm:flex items-center gap-1.5 rounded-full h-8 text-xs"
            >
              <Smartphone className="h-3.5 w-3.5" />
              Install
            </Button>
          )}
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <button
                type="button"
                className="w-9 h-9 rounded-full bg-primary/15 flex items-center justify-center cursor-pointer border border-primary/15 hover:border-primary/35 hover:shadow-sm transition-all outline-none"
                aria-label="Account menu"
              >
                <span className="text-sm font-semibold text-primary">{initial}</span>
              </button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-56">
              <DropdownMenuLabel className="font-normal">
                <div className="flex flex-col space-y-1">
                  <p className="text-sm font-medium leading-none">{displayName}</p>
                  <p className="text-xs leading-none text-muted-foreground break-all">{displayEmail}</p>
                </div>
              </DropdownMenuLabel>
              <DropdownMenuSeparator />
              {!isSignedIn ? (
                <DropdownMenuItem
                  className="cursor-pointer"
                  onClick={(e) => {
                    e.preventDefault();
                    setAuthTab("login");
                    setLoginOpen(true);
                  }}
                >
                  <User className="mr-2 h-4 w-4" />
                  <span>Sign in</span>
                </DropdownMenuItem>
              ) : (
                <>
                  <DropdownMenuItem
                    className="cursor-pointer"
                    onSelect={() => {
                      navigate("/settings");
                    }}
                  >
                    <Settings className="mr-2 h-4 w-4" />
                    <span>Settings</span>
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    className="cursor-pointer"
                    disabled={isExportingDirectory}
                    onClick={(e) => {
                      e.preventDefault();
                      onExportDirectory?.();
                    }}
                  >
                    {isExportingDirectory ? (
                      <>
                        <span className="mr-2 h-4 w-4 rounded-full border-2 border-foreground/30 border-t-foreground animate-spin" />
                        <span>Exporting…</span>
                      </>
                    ) : (
                      <>
                        <FolderDown className="mr-2 h-4 w-4" />
                        <span>Export all notes</span>
                      </>
                    )}
                  </DropdownMenuItem>
                  <DropdownMenuSeparator />
                  <DropdownMenuItem
                    className="cursor-pointer text-destructive focus:text-destructive"
                    onClick={(e) => {
                      e.preventDefault();
                      logoutMut.mutate();
                    }}
                  >
                    <LogOut className="mr-2 h-4 w-4" />
                    <span>Sign out</span>
                  </DropdownMenuItem>
                </>
              )}
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </div>

      <Dialog
        open={loginOpen}
        onOpenChange={(open) => {
          setLoginOpen(open);
          if (!open) {
            setAuthTab("login");
            setLoginPass("");
            setRegEmail("");
          }
        }}
      >
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{authTab === "login" ? "Sign in" : "Register"}</DialogTitle>
          </DialogHeader>
          <div className="flex gap-2 border-b border-border pb-2">
            <Button
              type="button"
              variant={authTab === "login" ? "secondary" : "ghost"}
              size="sm"
              className="flex-1"
              onClick={() => setAuthTab("login")}
            >
              Sign in
            </Button>
            <Button
              type="button"
              variant={authTab === "register" ? "secondary" : "ghost"}
              size="sm"
              className="flex-1"
              onClick={() => setAuthTab("register")}
            >
              Register
            </Button>
          </div>
          <form onSubmit={handleAuthSubmit} className="grid gap-4 py-2">
            <div className="grid gap-2">
              <Label htmlFor="login-username">{authTab === "login" ? "Username or email" : "Username"}</Label>
              <Input
                id="login-username"
                autoComplete="username"
                placeholder={authTab === "login" ? "Username or email" : undefined}
                value={loginUser}
                onChange={(e) => setLoginUser(e.target.value)}
              />
            </div>
            {authTab === "register" && (
              <div className="grid gap-2">
                <Label htmlFor="reg-email">Email</Label>
                <Input
                  id="reg-email"
                  type="email"
                  autoComplete="email"
                  value={regEmail}
                  onChange={(e) => setRegEmail(e.target.value)}
                />
              </div>
            )}
            <div className="grid gap-2">
              <Label htmlFor="login-password">Password</Label>
              <Input
                id="login-password"
                type="password"
                autoComplete={authTab === "login" ? "current-password" : "new-password"}
                value={loginPass}
                onChange={(e) => setLoginPass(e.target.value)}
              />
            </div>
            <DialogFooter className="pt-2">
              <Button type="button" variant="outline" onClick={() => setLoginOpen(false)}>
                Cancel
              </Button>
              {authTab === "login" ? (
                <Button
                  type="submit"
                  disabled={loginMut.isPending || !loginUser.trim() || !loginPass}
                >
                  {loginMut.isPending ? "Signing in…" : "Sign in"}
                </Button>
              ) : (
                <Button
                  type="submit"
                  disabled={
                    registerMut.isPending ||
                    !loginUser.trim() ||
                    !loginPass ||
                    !regEmail.includes("@")
                  }
                >
                  {registerMut.isPending ? "Submitting…" : "Register"}
                </Button>
              )}
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </header>
  );
}
