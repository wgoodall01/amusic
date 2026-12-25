import { useToken } from "@/auth";
import { safeReturnTo } from "@/return_to";
import { Sidebar } from "@/sidebar";
import { createFileRoute, Navigate, Outlet, useRouter } from "@tanstack/react-router";
import { useState } from "react";

// Every page in the _app folder needs a login
export const Route = createFileRoute("/_app")({ component: App });

function App() {
  if (!useToken()) return <ToLogin />;
  return (
    <div className="flex max-md:min-h-dvh max-md:flex-col-reverse">
      <Sidebar />
      <div className="min-w-0 flex-1 pt-[env(safe-area-inset-top)] pr-[env(safe-area-inset-right)]">
        <Outlet />
      </div>
    </div>
  );
}

function ToLogin() {
  const router = useRouter();
  // Only the page that we were on at first: the address changes before this goes away
  const [returnTo] = useState(() => safeReturnTo(router.state.location.href));
  return <Navigate to="/login" search={{ returnTo }} replace />;
}
