import { useToken } from "@/auth";
import { createFileRoute, Navigate, Outlet } from "@tanstack/react-router";

// Every page in the _app folder needs a login
export const Route = createFileRoute("/_app")({ component: App });

function App() {
  return useToken() ? <Outlet /> : <Navigate to="/login" replace />;
}
