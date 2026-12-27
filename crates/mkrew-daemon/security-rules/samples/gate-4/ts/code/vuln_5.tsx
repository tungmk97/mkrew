import Handlebars from "handlebars";

type Props = {
  searchParams: Promise<{ greeting?: string }>;
};

const context = { user: "member", year: new Date().getFullYear() };

export default async function WelcomePreview({ searchParams }: Props) {
  const { greeting = "Hello {{user}}" } = await searchParams;
  const render = Handlebars.compile(greeting);

  return (
    <section>
      <h2>Preview</h2>
      <p>{render(context)}</p>
    </section>
  );
}
