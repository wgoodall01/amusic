import type { MediaPlayerInfo, PageGroup, PlayerDetails } from "@/api_client";
import {
  mutationAdminConfigReset,
  mutationAdminMediaPlayerRestart,
  mutationAdminMediaPlayerUpdate,
  mutationAdminConfigSet,
  queryAdminConfigList,
  queryAdminMediaPlayerList,
} from "@/api_client/@tanstack/react-query.gen";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Skeleton } from "@/components/ui/skeleton";
import { Switch } from "@/components/ui/switch";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { onSubmit, Problem, TextField } from "@/form";
import { duration } from "@/music";
import { Section, Sections } from "@/page";
import { doing } from "@/player";
import { Battery } from "@/player_icon";
import { leaderOf, nowOn, volumeOf } from "@/player_stream";
import { ArrowSquareOutIcon } from "@phosphor-icons/react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/settings/media_player")({ component: MediaPlayers });

function MediaPlayers() {
  const protocols = useQuery({ ...queryAdminMediaPlayerList(), refetchInterval: 2000 });
  const restart = useMutation({
    ...mutationAdminMediaPlayerRestart(),
    onSuccess: useLookAgain(),
  });
  return (
    <>
      <Problem error={protocols.error ?? restart.error} />
      {protocols.isPending && <Skeleton className="h-40 w-full rounded-2xl" />}
      <Sections>
        {protocols.data?.map((protocol) => (
          <Protocol key={protocol.protocol_id} protocol={protocol} />
        ))}
      </Sections>
      <Button
        variant="outline"
        className="self-start"
        disabled={restart.isPending}
        onClick={() => restart.mutate({})}
      >
        Restart All
      </Button>
    </>
  );
}

function useLookAgain() {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ queryKey: queryAdminMediaPlayerList().queryKey });
}

function Protocol({ protocol }: { protocol: MediaPlayerInfo }) {
  const { protocol_id, name } = protocol;
  const update = useMutation({ ...mutationAdminMediaPlayerUpdate(), onSuccess: useLookAgain() });
  // What was asked for, until we know what came of it
  const enabled = (update.isPending ? update.variables.body.enabled : null) ?? protocol.enabled;
  return (
    <Section
      title={name}
      action={
        <label className="flex items-center gap-2 text-sm">
          {enabled ? "Enabled" : "Disabled"}
          <Switch
            aria-label={name}
            checked={enabled}
            onCheckedChange={(enabled) =>
              update.mutate({ path: { protocol_id }, body: { enabled } })
            }
          />
        </label>
      }
    >
      <Problem error={update.error} />
      {enabled && (
        <>
          <State protocol={protocol} />
          <PlayerTable players={protocol.players} />
          {protocol_id === "sonos" && <SonosBootstrapHost />}
        </>
      )}
    </Section>
  );
}

const time = (date: string) =>
  new Date(date).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "medium" });

function State({ protocol }: { protocol: MediaPlayerInfo }) {
  const { state, since, error, next_try_at } = protocol;
  return (
    <dl className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 [&>dt]:text-muted-foreground">
      <dt>Monitor</dt>
      <dd>
        {{ running: "Running", waiting: "Failed", off: "Off", stopped: "Stopped" }[state]} since{" "}
        {time(since)}
      </dd>
      {next_try_at && (
        <>
          <dt>Next try</dt>
          <dd>{time(next_try_at)}</dd>
        </>
      )}
      {error && (
        <>
          <dt>Last error</dt>
          <dd className="wrap-anywhere">{error}</dd>
        </>
      )}
    </dl>
  );
}

function PlayerTable({ players }: { players: PlayerDetails[] }) {
  if (players.length === 0) return <p className="text-muted-foreground">No players found.</p>;
  return (
    <Table>
      <TableHeader>
        <TableRow>
          <TableHead>Name</TableHead>
          <TableHead>IP Address</TableHead>
          <TableHead>State</TableHead>
          <TableHead>Position</TableHead>
          <TableHead>Volume</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {players.map((player) => {
          const { id, name, serial, ip, pages } = player;
          const leader = leaderOf(player);
          const now = nowOn(player);
          return (
            <TableRow key={id}>
              <TableCell>
                <span className="flex items-center gap-2">
                  {name}
                  <Battery of={player} />
                </span>
                <span className="block text-xs text-muted-foreground">{serial ?? id}</span>
              </TableCell>
              <TableCell>
                <span className="flex items-center gap-1 tabular-nums">
                  {ip}
                  <Pages name={name} groups={pages} />
                </span>
              </TableCell>
              <TableCell className="whitespace-normal">
                {leader
                  ? `Grouped to ${players.find(({ id }) => id === leader)?.name ?? leader}`
                  : doing(player)}
              </TableCell>
              <TableCell className="tabular-nums">
                {now?.current && duration(now.position_ms)}
              </TableCell>
              <TableCell className="tabular-nums">
                {volumeOf(player)}
                {player.playback_state?.muted && " (muted)"}
              </TableCell>
            </TableRow>
          );
        })}
      </TableBody>
    </Table>
  );
}

/** What a player says about itself, on its own web server. */
function Pages({ name, groups }: { name: string; groups: PageGroup[] }) {
  if (groups.length === 0) return null;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={<Button variant="ghost" size="icon-sm" aria-label={`Pages of ${name}`} />}
      >
        <ArrowSquareOutIcon />
      </DropdownMenuTrigger>
      <DropdownMenuContent className="w-60">
        {groups.map((group) => (
          <DropdownMenuGroup key={group.name}>
            <DropdownMenuLabel>{group.name}</DropdownMenuLabel>
            {group.pages.map(({ name, url }) => (
              <DropdownMenuItem
                key={url}
                render={<a href={url} target="_blank" rel="noreferrer" />}
              >
                {name}
              </DropdownMenuItem>
            ))}
          </DropdownMenuGroup>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

const HOST = "media_player.sonos.bootstrap_host";

function SonosBootstrapHost() {
  const queryClient = useQueryClient();
  const onSuccess = () => queryClient.invalidateQueries();
  const set = useMutation({ ...mutationAdminConfigSet(), onSuccess });
  const reset = useMutation({ ...mutationAdminConfigReset(), onSuccess });
  const config = useQuery(queryAdminConfigList());
  const entry = config.data?.find(({ id }) => id === HOST);
  if (!entry) return <Problem error={config.error} />;
  return (
    <form
      className="max-w-md space-y-4"
      onSubmit={onSubmit((field) => {
        const value = field("host").trim();
        if (value) set.mutate({ path: { id: HOST }, body: { value } });
        else reset.mutate({ path: { id: HOST } });
      })}
    >
      <TextField
        label="Speaker address"
        name="host"
        required={false}
        defaultValue={typeof entry.value === "string" ? entry.value : ""}
        placeholder="192.168.1.20"
        autoComplete="off"
        autoCapitalize="off"
        spellCheck={false}
      />
      <p className="text-sm text-muted-foreground">
        A firewall or a container’s network can hide the speakers from the server. If yours are
        missing, enter the IP address of one of them. It knows the others.
      </p>
      <Problem error={set.error ?? reset.error} />
      <Button type="submit" variant="outline" disabled={set.isPending || reset.isPending}>
        Save
      </Button>
    </form>
  );
}
