import type { ErrorResponse } from "@/api_client";
import type { InputHTMLAttributes } from "react";

export function Field({
  label,
  ...input
}: { label: string } & InputHTMLAttributes<HTMLInputElement>) {
  return (
    <p>
      <label>
        {label} <input required {...input} />
      </label>
    </p>
  );
}

/** Why a request failed. Without an answer from the API, the error isn't one of its own. */
export function Problem({ error }: { error: ErrorResponse | null }) {
  if (error === null) return null;
  return <p role="alert">{error.error ?? "The server can't be reached."}</p>;
}
