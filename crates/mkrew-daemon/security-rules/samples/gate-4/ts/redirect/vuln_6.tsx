import { createFileRoute, redirect } from "@tanstack/react-router";
import { z } from "zod";

export const Route = createFileRoute("/login")({
  validateSearch: z.object({ redirect: z.string().optional() }),
  beforeLoad: ({ context, search }) => {
    if (context.auth.isAuthenticated && search.redirect) {
      throw redirect({ href: search.redirect });
    }
  },
  component: LoginForm,
});

function LoginForm() {
  return (
    <form method="post" action="/session">
      <input name="username" autoComplete="username" />
      <button type="submit">Log in</button>
    </form>
  );
}
