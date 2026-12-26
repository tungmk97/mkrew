'use server';

import { execFile } from 'node:child_process';
import { promisify } from 'node:util';

const execFileAsync = promisify(execFile);

class PdfExporter {
  constructor(binary = 'wkhtmltopdf') {
    this.binary = binary;
  }

  async export({ title, input }) {
    const command = [this.binary, '--title', `"${title}"`, input, '/tmp/report.pdf'].join(' ');
    await execFileAsync(command, { shell: true });
    return '/tmp/report.pdf';
  }
}

export async function exportReport(formData) {
  const exporter = new PdfExporter();
  return exporter.export({ title: formData.get('title'), input: '/srv/reports/latest.html' });
}
