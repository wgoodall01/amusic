import type { ErrorResponse, SessionInfo } from "@/api_client";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Item,
  ItemActions,
  ItemContent,
  ItemDescription,
  ItemGroup,
  ItemTitle,
} from "@/components/ui/item";
import { Skeleton } from "@/components/ui/skeleton";
import { Problem } from "@/form";

export const when = (time: string) =>
  new Date(time).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

/** Which browser and what it runs on, from how it describes itself. */
function device(userAgent: string | null) {
  const is = (pattern: RegExp) => pattern.test(userAgent ?? "");
  const browser =
    (is(/Edg/) && "Edge") ||
    (is(/Firefox|FxiOS/) && "Firefox") ||
    (is(/Chrome|CriOS/) && "Chrome") ||
    (is(/Safari/) && "Safari");
  const system =
    (is(/iPhone/) && "iPhone") ||
    (is(/iPad/) && "iPad") ||
    (is(/Android/) && "Android") ||
    // Safari on an iPad says that it's a Mac
    (is(/Macintosh/) && (browser === "Safari" ? "Mac or iPad" : "Mac")) ||
    (is(/Windows/) && "Windows") ||
    (is(/Linux/) && "Linux");
  return [browser, system].filter(Boolean).join(" on ") || userAgent || "Unknown device";
}

/** Where someone is logged in. */
export function Sessions(props: {
  sessions: { data?: SessionInfo[]; error: ErrorResponse | null };
  end: (id: string) => void;
  endAll: () => void;
  ending: { isPending: boolean; error: ErrorResponse | null };
}) {
  const { data, error } = props.sessions;
  return (
    <>
      <Problem error={error ?? props.ending.error} />
      {!data && !error && <Skeleton className="h-16 w-full rounded-2xl" />}
      {data?.length === 0 && <p className="text-muted-foreground">Not logged in anywhere.</p>}
      {data && data.length > 0 && (
        <>
          <ItemGroup data-testid="sessions">
            {data.map((session) => (
              <Item key={session.id} variant="outline" role="listitem">
                <ItemContent>
                  <ItemTitle>
                    {device(session.user_agent)}
                    {session.is_this && <Badge variant="secondary">This session</Badge>}
                  </ItemTitle>
                  <ItemDescription>
                    Last used {when(session.last_used_at)}
                    {session.ip && ` from ${session.ip}`}
                  </ItemDescription>
                </ItemContent>
                <ItemActions>
                  <Button
                    variant="outline"
                    disabled={props.ending.isPending}
                    onClick={() => props.end(session.id)}
                  >
                    End
                  </Button>
                </ItemActions>
              </Item>
            ))}
          </ItemGroup>
          {data.length > 1 && (
            <Button variant="outline" disabled={props.ending.isPending} onClick={props.endAll}>
              End all sessions
            </Button>
          )}
        </>
      )}
    </>
  );
}
