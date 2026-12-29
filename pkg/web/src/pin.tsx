import { CheckField, TextField } from "@/form";
import { useState, type ComponentProps } from "react";

// Not a password field, or the browser would save the PIN as the password
const secret = {
  inputMode: "numeric",
  autoComplete: "off",
  className: "[-webkit-text-security:disc]",
} satisfies ComponentProps<"input">;

/** For choosing a PIN. Read them with `chosenPin`. `none` says what having no PIN means, if that's allowed. */
export function PinFields({ none }: { none?: string }) {
  const [skip, setSkip] = useState(false);
  const digits = { ...secret, pattern: "[0-9]{4,12}", maxLength: 12, title: "4 to 12 digits" };
  return (
    <>
      {!skip && (
        <>
          <TextField label="New PIN, 4 to 12 digits" name="pin" {...digits} />
          <TextField label="Confirm new PIN" name="confirm_pin" {...digits} />
        </>
      )}
      {none && (
        <CheckField name="no_pin" checked={skip} onCheckedChange={setSkip}>
          No PIN: {none}
        </CheckField>
      )}
    </>
  );
}

/** Null for no PIN, and undefined if the two aren't the same. */
export function chosenPin(field: (name: string) => string) {
  if (field("no_pin") === "on") return null;
  return field("pin") === field("confirm_pin") ? field("pin") : undefined;
}

/** A dot for each digit. It's done when they're all there. */
export function PinInput(props: {
  label: string;
  length: number;
  disabled: boolean;
  onDone: (pin: string) => void;
}) {
  const { label, length, disabled, onDone } = props;
  const [pin, setPin] = useState("");
  return (
    <div className="relative rounded-2xl has-focus-visible:ring-3 has-focus-visible:ring-ring/50">
      <div aria-hidden className="flex h-14 items-center justify-center gap-3" data-testid="dots">
        {Array.from({ length }, (_, i) => (
          <span
            key={i}
            data-filled={i < pin.length || undefined}
            className="size-3.5 rounded-full border-2 border-foreground/40 data-filled:border-foreground data-filled:bg-foreground"
          />
        ))}
      </div>
      <input
        {...secret}
        aria-label={label}
        className="absolute inset-0 w-full cursor-pointer opacity-0"
        autoFocus
        value={pin}
        maxLength={length}
        readOnly={disabled}
        onChange={(event) => {
          const typed = event.target.value.replace(/\D/g, "");
          setPin(typed);
          if (typed.length === length) onDone(typed);
        }}
      />
    </div>
  );
}
