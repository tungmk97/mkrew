import { createFileRoute, redirect } from "@tanstack/react-router";
import { z } from "zod";

const ProjectId = z.string().uuid();

export const Route = createFileRoute("/projects/$projectId/")({
  beforeLoad: ({ params }) => {
    const projectId = ProjectId.parse(params.projectId);
    throw redirect({ to: "/projects/$projectId/overview", params: { projectId } });
  },
});
