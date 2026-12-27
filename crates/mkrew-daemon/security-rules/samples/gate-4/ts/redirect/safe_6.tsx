import { createFileRoute, redirect } from "@tanstack/react-router";

export const Route = createFileRoute("/projects/$projectId/")({
  beforeLoad: ({ context, params }) => {
    if (!context.auth.isAuthenticated) {
      throw redirect({ to: "/login" });
    }
    throw redirect({
      to: "/projects/$projectId/overview",
      params: { projectId: params.projectId },
    });
  },
});
