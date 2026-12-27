import { createFileRoute } from "@tanstack/react-router";
import { z } from "zod";

export const Route = createFileRoute("/announce")({
  validateSearch: z.object({ title: z.string().default(""), body: z.string().default("") }),
  component: Announcement,
});

function Announcement() {
  const { title, body } = Route.useSearch();

  return (
    <section>
      <h2>{title}</h2>
      {body.split("\n").map((line, index) => (
        <p key={index}>{line}</p>
      ))}
    </section>
  );
}
