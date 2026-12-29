import type { NewPasswordReset, Permission, UserInfo, UserState } from "@/api_client";
import {
  mutationAdminUserPasswordResetCreate,
  mutationAdminUserCreate,
  mutationAdminUserDelete,
  mutationAdminUserPasswordRemove,
  mutationAdminUserPasswordSet,
  mutationAdminUserPinRemove,
  mutationAdminUserPinSet,
  mutationAdminUserUpdate,
  queryAuthMetadataGet,
} from "@/api_client/@tanstack/react-query.gen";
import {
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { RadioGroup } from "@/components/ui/radio-group";
import { CheckField, CopyField, onSubmit, Problem, RadioCard, TextField } from "@/form";
import { useDone } from "@/libraries";
import { chosenPin, PinFields } from "@/pin";
import { when } from "@/sessions";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

const permissions = [
  ["read", "Read", "See what's in the libraries"],
  ["play", "Play", "Listen to it"],
  ["write", "Write", "Change what's in the libraries"],
  ["admin", "Admin", "Manage users, libraries and settings. Includes the others."],
] as const;

/** "Admin", or "Read, Play". */
export const permissionNames = (has: Permission) =>
  has.admin
    ? "Admin"
    : permissions
        .filter(([key]) => has[key])
        .map(([, name]) => name)
        .join(", ") || "No permissions";

export function PermissionFields(props: {
  value: Permission;
  onChange: (value: Permission) => void;
}) {
  const { value, onChange } = props;
  return (
    <div role="group" aria-label="Permissions" className="space-y-3">
      <p className="text-sm font-medium">Permissions</p>
      {permissions.map(([key, name, description]) => (
        <CheckField
          key={key}
          aria-label={name}
          checked={value[key] || value.admin}
          disabled={value.admin && key !== "admin"}
          onCheckedChange={(checked) =>
            // The API wants an admin to have the others too
            onChange(
              key === "admin" && checked
                ? { admin: true, read: true, write: true, play: true }
                : { ...value, [key]: checked }
            )
          }
        >
          {name}
          <span className="block font-normal text-muted-foreground">{description}</span>
        </CheckField>
      ))}
    </div>
  );
}

/** Says when a user isn't like the others. */
export function StateBadge({ state }: { state: UserState }) {
  if (state === "active") return null;
  return state === "invited" ? (
    <Badge variant="secondary">Invited</Badge>
  ) : (
    <Badge variant="destructive">Disabled</Badge>
  );
}

/** A checkbox called `end_sessions`. */
export function EndSessions({ children }: { children: string }) {
  return (
    <CheckField name="end_sessions" defaultChecked>
      {children}
    </CheckField>
  );
}

function ResetLink({ reset, name }: { reset: NewPasswordReset; name: string }) {
  return (
    <>
      <CopyField
        label="Link"
        value={`${window.location.origin}/reset?${new URLSearchParams({ code: reset.code })}`}
      />
      <p className="text-sm text-muted-foreground">
        Send this to {name}. It works once, until {when(reset.expires_at)}.
      </p>
    </>
  );
}

export function InviteDialog({ close }: { close: () => void }) {
  const [permission, setPermission] = useState<Permission>({
    admin: false,
    read: true,
    write: false,
    play: true,
  });
  const [method, setMethod] = useState("link");
  const queryClient = useQueryClient();
  const done = useDone(close);
  const link = useMutation(mutationAdminUserPasswordResetCreate());
  const create = useMutation({
    ...mutationAdminUserCreate(),
    onSuccess: (user) => {
      if (user.state !== "invited") return done();
      link.mutate({ path: { id: user.id } });
      return queryClient.invalidateQueries(); // However this is closed
    },
  });

  if (create.data && create.data.state === "invited")
    return (
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{create.data.name} is invited</DialogTitle>
        </DialogHeader>
        {link.data && <ResetLink reset={link.data} name={create.data.name} />}
        <Problem error={link.error} />
        <DialogFooter>
          <Button onClick={close}>Done</Button>
        </DialogFooter>
      </DialogContent>
    );

  return (
    <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto">
      <form
        className="grid gap-6"
        onSubmit={onSubmit((field) =>
          create.mutate({
            body: {
              name: field("name"),
              email: field("email"),
              password: method === "password" ? field("password") : null,
              permission,
            },
          })
        )}
      >
        <DialogHeader>
          <DialogTitle>Invite user</DialogTitle>
        </DialogHeader>
        <TextField label="Name" name="name" autoComplete="off" />
        <TextField label="Email" name="email" type="email" autoComplete="off" />
        <PermissionFields value={permission} onChange={setPermission} />
        <RadioGroup
          aria-label="How they get a password"
          value={method}
          onValueChange={(value) => setMethod(String(value))}
        >
          <RadioCard value="link">
            Invite link
            <span className="block font-normal text-muted-foreground">
              They choose their own password. You send them the link.
            </span>
          </RadioCard>
          <RadioCard value="password">Set password</RadioCard>
        </RadioGroup>
        {method === "password" && (
          <TextField label="Password" name="password" type="password" autoComplete="new-password" />
        )}
        <Problem error={create.error} />
        <DialogFooter>
          <Button type="submit" disabled={create.isPending}>
            {method === "link" ? "Create link" : "Create user"}
          </Button>
        </DialogFooter>
      </form>
    </DialogContent>
  );
}

export function LinkDialog({ user, close }: { user: UserInfo; close: () => void }) {
  const create = useMutation(mutationAdminUserPasswordResetCreate());
  return (
    <DialogContent>
      <DialogHeader>
        <DialogTitle>{linkName(user)}</DialogTitle>
        {!create.data && (
          <DialogDescription>
            With it, {user.name} can choose a new password. If you made a link for them before, that
            one stops working.
          </DialogDescription>
        )}
      </DialogHeader>
      {create.data && <ResetLink reset={create.data} name={user.name} />}
      <Problem error={create.error} />
      <DialogFooter>
        {create.data ? (
          <Button onClick={close}>Done</Button>
        ) : (
          <Button
            disabled={create.isPending}
            onClick={() => create.mutate({ path: { id: user.id } })}
          >
            Create link
          </Button>
        )}
      </DialogFooter>
    </DialogContent>
  );
}

export const linkName = (user: UserInfo) =>
  user.state === "invited" ? "Invite link" : "Password reset link";

export function PasswordDialog({ user, close }: { user: UserInfo; close: () => void }) {
  const [removing, setRemoving] = useState(false);
  const onSuccess = useDone(close);
  const set = useMutation({ ...mutationAdminUserPasswordSet(), onSuccess });
  const remove = useMutation({ ...mutationAdminUserPasswordRemove(), onSuccess });
  const path = { id: user.id };

  if (removing)
    return (
      <DialogContent>
        <form
          className="grid gap-6"
          onSubmit={onSubmit((field) =>
            remove.mutate({ path, query: { end_sessions: field("end_sessions") === "on" } })
          )}
        >
          <DialogHeader>
            <DialogTitle>Remove {user.name}’s password?</DialogTitle>
            <DialogDescription>
              They won’t be able to log in with it. To let them back in, set a password or send them
              a link.
            </DialogDescription>
          </DialogHeader>
          <EndSessions>Log them out everywhere</EndSessions>
          <Problem error={remove.error} />
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => setRemoving(false)}>
              Back
            </Button>
            <Button type="submit" variant="destructive" disabled={remove.isPending}>
              Remove password
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    );

  return (
    <DialogContent>
      <form
        className="grid gap-6"
        onSubmit={onSubmit((field) =>
          set.mutate({
            path,
            body: {
              password: field("password"),
              end_sessions: field("end_sessions") === "on",
            },
          })
        )}
      >
        <DialogHeader>
          <DialogTitle>Set {user.name}’s password</DialogTitle>
        </DialogHeader>
        <TextField
          label="New password"
          name="password"
          type="password"
          autoComplete="new-password"
        />
        <EndSessions>Log them out everywhere</EndSessions>
        <Problem error={set.error} />
        <DialogFooter>
          {user.has_password && (
            <Button
              type="button"
              variant="destructive"
              className="sm:mr-auto"
              onClick={() => setRemoving(true)}
            >
              Remove password…
            </Button>
          )}
          <Button type="submit" disabled={set.isPending}>
            Set password
          </Button>
        </DialogFooter>
      </form>
    </DialogContent>
  );
}

/** Whether people log in from the home screen. PINs do nothing otherwise. */
export const useHomeScreen = () => useQuery(queryAuthMetadataGet()).data?.login_screen === "home";

export const pinStatus = ({ pin_length }: UserInfo) =>
  pin_length === null ? "PIN not chosen yet" : pin_length === 0 ? "No PIN" : "Has a PIN";

export function PinDialog({ user, close }: { user: UserInfo; close: () => void }) {
  const [mismatch, setMismatch] = useState(false);
  const onSuccess = useDone(close);
  const set = useMutation({ ...mutationAdminUserPinSet(), onSuccess });
  const remove = useMutation({ ...mutationAdminUserPinRemove(), onSuccess });
  const path = { id: user.id };
  return (
    <DialogContent>
      <form
        className="grid gap-6"
        onSubmit={onSubmit((field) => {
          const pin = chosenPin(field);
          setMismatch(pin === undefined);
          if (pin !== undefined) set.mutate({ path, body: { pin } });
        })}
      >
        <DialogHeader>
          <DialogTitle>Set {user.name}’s PIN</DialogTitle>
          {user.pin_length !== null && (
            <DialogDescription>
              If you remove it, {user.name} chooses a new one at the next login, with their
              password.
            </DialogDescription>
          )}
        </DialogHeader>
        <PinFields none={user.permission.admin ? undefined : `anyone can log in as ${user.name}`} />
        <Problem
          error={mismatch ? { error: "The PINs aren’t the same." } : (set.error ?? remove.error)}
        />
        <DialogFooter>
          {user.pin_length !== null && (
            <Button
              type="button"
              variant="destructive"
              className="sm:mr-auto"
              disabled={remove.isPending}
              onClick={() => remove.mutate({ path })}
            >
              Remove PIN
            </Button>
          )}
          <Button type="submit" disabled={set.isPending}>
            Set PIN
          </Button>
        </DialogFooter>
      </form>
    </DialogContent>
  );
}

export function DisableDialog({ user, close }: { user: UserInfo; close: () => void }) {
  const update = useMutation({ ...mutationAdminUserUpdate(), onSuccess: useDone(close) });
  return (
    <AlertDialogContent>
      <AlertDialogHeader>
        <AlertDialogTitle>Disable {user.name}?</AlertDialogTitle>
        <AlertDialogDescription>
          This logs them out everywhere, and stops their API keys and links from working. You can
          enable them again.
        </AlertDialogDescription>
      </AlertDialogHeader>
      <Problem error={update.error} />
      <AlertDialogFooter>
        <AlertDialogCancel>Cancel</AlertDialogCancel>
        <AlertDialogAction
          variant="destructive"
          disabled={update.isPending}
          onClick={() => update.mutate({ path: { id: user.id }, body: { disabled: true } })}
        >
          Disable
        </AlertDialogAction>
      </AlertDialogFooter>
    </AlertDialogContent>
  );
}

export function DeleteUserDialog(props: {
  user: UserInfo;
  close: () => void;
  onDeleted: () => void;
}) {
  const { user } = props;
  const remove = useMutation({ ...mutationAdminUserDelete(), onSuccess: props.onDeleted });
  return (
    <AlertDialogContent>
      <AlertDialogHeader>
        <AlertDialogTitle>Delete {user.name}?</AlertDialogTitle>
        <AlertDialogDescription>
          This also deletes their API keys. You can’t undo it.
        </AlertDialogDescription>
      </AlertDialogHeader>
      <Problem error={remove.error} />
      <AlertDialogFooter>
        <AlertDialogCancel>Cancel</AlertDialogCancel>
        <AlertDialogAction
          variant="destructive"
          disabled={remove.isPending}
          onClick={() => remove.mutate({ path: { id: user.id } })}
        >
          Delete
        </AlertDialogAction>
      </AlertDialogFooter>
    </AlertDialogContent>
  );
}
