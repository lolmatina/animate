import { FileUp, Plus } from "lucide-react";
import { useEffect, useState } from "react";
import { Link, useNavigate } from "react-router";

import { relativeTime, useProjects } from "@/entities/project";
import { ProjectActions } from "@/features/manage-projects";
import { useOpenProjectFile } from "@/features/open-save-project";
import { Button, ScrollArea } from "@/shared/ui";

function size(chars: number) {
  return chars < 1024 ? `${chars} B` : `${(chars / 1024).toFixed(1)} KB`;
}

/** `/projects`: the projects saved in this browser. */
export function ProjectsPage() {
  const navigate = useNavigate();
  const projects = useProjects();
  const openFile = useOpenProjectFile();
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    document.title = "Projects · AniMate";
  }, []);

  return (
    <div className="flex h-full flex-col">
      <header className="flex h-11 shrink-0 items-center gap-2 border-b px-4">
        <span className="text-sm font-semibold tracking-tight">AniMate</span>
      </header>
      <ScrollArea className="min-h-0 flex-1">
        <main className="mx-auto flex max-w-3xl flex-col gap-4 px-6 py-8">
          <div className="flex items-center gap-2">
            <h1 className="mr-auto text-lg font-semibold">Projects</h1>
            <Button
              variant="secondary"
              size="sm"
              onClick={() => {
                setError(null);
                void openFile().then(setError);
              }}
            >
              <FileUp /> Open file…
            </Button>
            <Button size="sm" onClick={() => void navigate("/projects/new")}>
              <Plus /> New project
            </Button>
          </div>
          <p className="text-muted-foreground">
            Projects are saved in this browser as you work. Save them to files to keep copies or
            move them to another browser.
          </p>
          {error && (
            <p role="alert" className="text-destructive">
              {error}
            </p>
          )}

          {projects.state === "error" && (
            <p role="alert" className="text-destructive">
              Projects could not be read: {projects.message}
            </p>
          )}
          {projects.state === "ready" && projects.value.length === 0 && (
            <div className="rounded-lg border border-dashed p-10 text-center text-muted-foreground">
              No projects yet. Create one, or open a project or runtime file.
            </div>
          )}
          {projects.state === "ready" && projects.value.length > 0 && (
            <ul className="flex flex-col divide-y rounded-lg border" aria-label="Projects">
              {projects.value.map((p) => (
                <li key={p.id} className="flex items-center gap-3 px-3 py-2 hover:bg-accent/40">
                  <Link
                    to={`/projects/${p.id}`}
                    className="flex min-w-0 flex-1 flex-col gap-0.5 rounded-sm outline-none focus-visible:ring-2 focus-visible:ring-ring"
                  >
                    <span className="truncate text-sm font-medium">{p.name}</span>
                    <span className="text-muted-foreground">
                      Edited {relativeTime(p.modified)} · {size(p.size)}
                    </span>
                  </Link>
                  <ProjectActions project={p} />
                </li>
              ))}
            </ul>
          )}
        </main>
      </ScrollArea>
    </div>
  );
}
