import type { PlayerInfo } from "@/api_client";
import { HERE } from "@/local_player";
import {
  BatteryChargingIcon,
  BatteryFullIcon,
  BatteryHighIcon,
  BatteryLowIcon,
  BatteryMediumIcon,
  BatteryWarningIcon,
  DeviceMobileIcon,
  DeviceTabletIcon,
  LaptopIcon,
  SpeakerHifiIcon,
} from "@phosphor-icons/react";
import type { ReactNode } from "react";

// Phosphor has no icons for these, so they're drawn like its own: "regular" lines are 16 wide, and "light" 12

function Drawn(props: { className?: string; width: number; children: ReactNode }) {
  return (
    <svg
      viewBox="0 0 256 256"
      className={props.className}
      fill="none"
      stroke="currentColor"
      strokeWidth={props.width}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      {props.children}
    </svg>
  );
}

const dot = { fill: "currentColor", stroke: "none" };

/** A hi-fi speaker with another behind it. */
export function SpeakerGroupIcon({ className }: { className?: string }) {
  return (
    <Drawn className={className} width={12}>
      <rect x="41" y="62" width="122" height="164" rx="8" />
      <circle cx="102" cy="163" r="30" />
      <circle cx="102" cy="100" r="10" {...dot} />
      <path d="M93 62V38a8 8 0 0 1 8-8h106a8 8 0 0 1 8 8v148a8 8 0 0 1-8 8h-44" />
    </Drawn>
  );
}

function AsleepIcon({ className }: { className?: string }) {
  return (
    <Drawn className={className} width={28}>
      <path d="M28 104h104L28 228h104M164 28h64l-64 76h64" />
    </Drawn>
  );
}

/** This device. A phone or tablet has no mouse. */
function DeviceIcon({ className }: { className?: string }) {
  const Icon = window.matchMedia("(pointer: fine)").matches
    ? LaptopIcon
    : Math.min(screen.width, screen.height) < 600
      ? DeviceMobileIcon
      : DeviceTabletIcon;
  return <Icon className={className} />;
}

/** What a player looks like. */
export function PlayerIcon({ of, className }: { of?: PlayerInfo; className?: string }) {
  if (of?.id === HERE) return <DeviceIcon className={className} />;
  switch (of?.icon) {
    case "soundbar":
      return (
        <Drawn className={className} width={16}>
          <rect x="16" y="88" width="224" height="80" rx="24" />
          <circle cx="68" cy="128" r="14" {...dot} />
          <circle cx="188" cy="128" r="14" {...dot} />
        </Drawn>
      );
    case "portable":
      return (
        <Drawn className={className} width={16}>
          <rect x="72" y="28" width="112" height="200" rx="40" />
          <path d="M72 180h112" />
          <circle cx="128" cy="68" r="12" {...dot} />
        </Drawn>
      );
    default:
      return <SpeakerHifiIcon className={className} />;
  }
}

/** How full its battery is, if it has one. */
export function Battery({ of }: { of: PlayerInfo }) {
  if (!of.battery) return null;
  const { percent, charging } = of.battery;
  const Icon = charging
    ? BatteryChargingIcon
    : percent <= 10
      ? BatteryWarningIcon
      : percent <= 35
        ? BatteryLowIcon
        : percent <= 65
          ? BatteryMediumIcon
          : percent <= 90
            ? BatteryHighIcon
            : BatteryFullIcon;
  return (
    <span className="inline-flex shrink-0 items-center gap-1 text-xs font-normal text-muted-foreground tabular-nums">
      <Icon aria-label={charging ? "Battery, charging" : "Battery"} className="size-4" />
      {percent}%
    </span>
  );
}

/** The icon in a box, which is colored in for the one that's `chosen`. */
export function PlayerWell({ of, chosen }: { of: PlayerInfo; chosen?: boolean }) {
  return (
    <span
      data-chosen={chosen || undefined}
      className="relative shrink-0 rounded-xl bg-foreground/5 p-2 data-chosen:bg-primary data-chosen:text-primary-foreground"
    >
      <PlayerIcon of={of} className="size-6" />
      {of.requires_wake && <AsleepIcon className="absolute top-1 right-1 size-3" />}
    </span>
  );
}
