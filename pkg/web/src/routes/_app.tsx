import { useToken } from "@/auth";
import { PlayerProvider } from "@/player";
import { BesidePlayer } from "@/player_panel";
import { safeReturnTo } from "@/return_to";
import { Sidebar } from "@/sidebar";
import { createFileRoute, Navigate, Outlet, useRouter } from "@tanstack/react-router";
import { useState } from "react";

// Every page in the _app folder needs a login
export const Route = createFileRoute("/_app")({ component: App });

function App() {
  if (!useToken()) return <ToLogin />;
  return (
    <PlayerProvider>
      <div className="flex max-md:min-h-dvh max-md:flex-col-reverse lg:h-dvh">
        <Sidebar />
        <BesidePlayer>
          <div className="pt-[env(safe-area-inset-top)] pr-[env(safe-area-inset-right)]">
            <Outlet />
          </div>
        </BesidePlayer>
      </div>
    </PlayerProvider>
  );
}

function ToLogin() {
  const router = useRouter();
  // Only the page that we were on at first: the address changes before this goes away
  const [returnTo] = useState(() => safeReturnTo(router.state.location.href));
  return <Navigate to="/login" search={{ returnTo }} replace />;
}
