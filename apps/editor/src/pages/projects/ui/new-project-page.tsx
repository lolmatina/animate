import { useEffect, useRef, useState } from "react";
import { Link, useNavigate } from "react-router";

import { initialDocument } from "@/shared/config";
import { projectStore } from "@/shared/lib";
import { Button } from "@/shared/ui";

/**
 * `/projects/new`: creates a project from the starter document (or from
 * `?fixture=<name>` in dev and test builds) and opens it.
 */
export function NewProjectPage() {
  const navigate = useNavigate();
  const [error, setError] = useState<string | null>(null);
  // Effects run twice in development; create one project.
  const started = useRef(false);

  useEffect(() => {
    if (started.current) return;
    started.current = true;
    const fixture = new URLSearchParams(location.search).get("fixture");
    void initialDocument(location.search)
      .then((json) => projectStore().create(fixture ?? "Untitled", json))
      .then((meta) => navigate(`/projects/${meta.id}`, { replace: true }))
      .catch((err: unknown) => setError(err instanceof Error ? err.message : String(err)));
  }, [navigate]);

  if (!error) return null;
  return (
    <div className="grid h-full place-items-center p-8">
      <div className="flex max-w-md flex-col items-center gap-3 text-center">
        <h1 className="text-base font-semibold">The project could not be created</h1>
        <p className="text-muted-foreground" role="alert">
          {error}
        </p>
        <Button asChild variant="secondary" size="sm">
          <Link to="/projects">All projects</Link>
        </Button>
      </div>
    </div>
  );
}
