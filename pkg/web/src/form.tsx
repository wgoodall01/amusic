import type { ErrorResponse } from "@/api_client";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Field, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { RadioGroupItem } from "@/components/ui/radio-group";
import { CheckIcon, CopyIcon, WarningIcon } from "@phosphor-icons/react";
import { useId, useRef, useState, type ComponentProps } from "react";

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
export function RadioCard(props: { value: string; disabled?: boolean; children: React.ReactNode }) {
  const { value, disabled, children } = props;
  return (
    <FieldLabel className="min-w-0">
      <Field orientation="horizontal" className="p-3" data-disabled={disabled}>
        <RadioGroupItem value={value} disabled={disabled} />
        <span className="min-w-0 flex-1">{children}</span>
      </Field>
    </FieldLabel>
  );
}

/** A checkbox with its label. In a form, `field(name) === "on"` when it's checked. */
export function CheckField({
  children,
  ...checkbox
}: { children: React.ReactNode } & ComponentProps<typeof Checkbox>) {
  const id = useId();
  return (
    <Field orientation="horizontal" className="items-start">
      <Checkbox id={id} className="mt-0.5" {...checkbox} />
      <FieldLabel htmlFor={id} className="block">
        {children}
      </FieldLabel>
    </Field>
  );
}

/** Something to copy and take elsewhere. */
export function CopyField({ label, value }: { label: string; value: string }) {
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  const [copied, setCopied] = useState(false);

  async function copy() {
    input.current?.select();
    // Browsers only have a clipboard over HTTPS, and a server at home may not
    if (window.isSecureContext) await navigator.clipboard.writeText(value);
    else document.execCommand("copy");
    setCopied(true);
  }

  return (
    <Field>
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      <div className="flex gap-2">
        <Input id={id} ref={input} readOnly value={value} onFocus={(e) => e.target.select()} />
        <Button type="button" onClick={copy}>
          {copied ? <CheckIcon data-icon="inline-start" /> : <CopyIcon data-icon="inline-start" />}
          {copied ? "Copied" : "Copy"}
        </Button>
      </div>
    </Field>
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
