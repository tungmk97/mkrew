import { createFileRoute } from "@tanstack/react-router";
import DOMPurify from "dompurify";
import { z } from "zod";

export const Route = createFileRoute("/announce")({
  validateSearch: z.object({ title: z.string().default(""), body: z.string().default("") }),
  component: Announcement,
});

function Announcement() {
  const { title, body } = Route.useSearch();
  const cleanBody = DOMPurify.sanitize(body);

  return (
    <section>
      <h2 dangerouslySetInnerHTML={{ __html: title }} />
      <div dangerouslySetInnerHTML={{ __html: cleanBody }} />
    </section>
  );
}
