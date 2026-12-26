import { NextRequest, NextResponse } from 'next/server';

type Step = { kind: 'trim' } | { kind: 'upper' } | { kind: 'slice'; length: number };

function applyStep(input: string, step: Step): string {
  switch (step.kind) {
    case 'trim':
      return input.trim();
    case 'upper':
      return input.toUpperCase();
    case 'slice':
      return input.slice(0, Number(step.length));
    default:
      return input;
  }
}

export async function POST(request: NextRequest) {
  const { text, steps } = (await request.json()) as { text: string; steps: Step[] };
  return NextResponse.json({ result: steps.reduce(applyStep, String(text)) });
}
