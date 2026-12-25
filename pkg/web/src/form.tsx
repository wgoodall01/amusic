import type { ErrorResponse } from "@/api_client";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Field, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { RadioGroupItem } from "@/components/ui/radio-group";
import { WarningIcon } from "@phosphor-icons/react";
import { useId, type ComponentProps } from "react";

export function TextField({ label, ...input }: { label: string } & ComponentProps<typeof Input>) {
  const id = useId();
  return (
    <Field>
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      <Input id={id} required {...input} />
    </Field>
  );
}

/** One choice in a `RadioGroup`. All of the card can be tapped, not only its dot. */
export function RadioCard({ value, children }: { value: string; children: React.ReactNode }) {
  return (
    <FieldLabel>
      <Field orientation="horizontal" className="p-2">
        <RadioGroupItem value={value} />
        <span>{children}</span>
      </Field>
    </FieldLabel>
  );
}

/** Reads a form's fields when it's submitted, instead of loading another page. */
export function onSubmit(submit: (field: (name: string) => string) => void) {
  return (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    event.stopPropagation(); // A dialog is inside its page, as far as React knows
    const form = new FormData(event.currentTarget);
    submit((name) => String(form.get(name) ?? ""));
  };
}

/** Why a request failed. Without an answer from the API, the error isn't one of its own. */
export function Problem({ error }: { error: ErrorResponse | null }) {
  if (error === null) return null;
  return (
    <Alert variant="destructive">
      <WarningIcon />
      <AlertDescription>{error.error ?? "The server can't be reached."}</AlertDescription>
    </Alert>
  );
}
