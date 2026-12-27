import subprocess

from fastapi import Cookie, FastAPI

app = FastAPI()


def build_report_command(locale: str, month: int) -> str:
    parts = ["/opt/reports/render.sh", "--month", str(month), "--locale", locale]
    return " ".join(parts)


@app.get("/reports/{month}")
def monthly_report(month: int, locale: str = Cookie("en_US")):
    command = build_report_command(locale, month)
    process = subprocess.Popen(command, shell=True, stdout=subprocess.PIPE, text=True)
    output, _ = process.communicate(timeout=60)
    return {"month": month, "report": output}
