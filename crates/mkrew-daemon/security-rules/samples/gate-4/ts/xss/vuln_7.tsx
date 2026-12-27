import { createFileRoute } from "@tanstack/react-router";
import { z } from "zod";

const searchSchema = z.object({
  highlight: z.string().max(80).catch(""),
});

export const Route = createFileRoute("/glossary")({
  validateSearch: searchSchema,
  component: Glossary,
});

const TEXT = "A daemon is a program that runs in the background.";

function Glossary() {
  const { highlight } = Route.useSearch();
  const html = highlight ? TEXT.replaceAll(highlight, `<mark>${highlight}</mark>`) : TEXT;
  const banner = highlight ? `Showing matches for ${highlight}` : "Glossary";

  return (
    <section>
      <h1 dangerouslySetInnerHTML={{ __html: banner }} />
      <p dangerouslySetInnerHTML={{ __html: html }} />
    </section>
  );
}
