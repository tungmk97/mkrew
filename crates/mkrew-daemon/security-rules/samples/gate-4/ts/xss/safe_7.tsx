import { createFileRoute } from "@tanstack/react-router";
import { z } from "zod";

export const Route = createFileRoute("/glossary")({
  validateSearch: z.object({ highlight: z.string().max(80).catch("") }),
  component: Glossary,
});

const TEXT = "A daemon is a program that runs in the background.";

function Glossary() {
  const { highlight } = Route.useSearch();
  const parts = highlight ? TEXT.split(highlight) : [TEXT];

  return (
    <p>
      {parts.map((part, index) => (
        <span key={index}>
          {index > 0 && <mark>{highlight}</mark>}
          {part}
        </span>
      ))}
    </p>
  );
}
