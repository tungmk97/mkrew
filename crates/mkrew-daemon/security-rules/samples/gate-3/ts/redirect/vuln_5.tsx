import { createFileRoute, redirect } from "@tanstack/react-router";
import { z } from "zod";

export const Route = createFileRoute("/sso/complete")({
  validateSearch: z.object({ goto: z.string().url().optional() }),
  beforeLoad: ({ search }) => {
    if (search.goto) {
      const target = new URL(search.goto);
      if (target.protocol === "https:") {
        throw redirect({ href: target.href });
      }
    }
  },
  component: () => <p>Signed in.</p>,
});
