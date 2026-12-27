import Handlebars from "handlebars";

const render = Handlebars.compile("Hello {{name}}, welcome to {{team}}!");

type Props = {
  searchParams: Promise<{ name?: string; team?: string }>;
};

export default async function WelcomePreview({ searchParams }: Props) {
  const { name = "there", team = "the team" } = await searchParams;

  return (
    <section>
      <h2>Preview</h2>
      <p>{render({ name, team })}</p>
    </section>
  );
}
