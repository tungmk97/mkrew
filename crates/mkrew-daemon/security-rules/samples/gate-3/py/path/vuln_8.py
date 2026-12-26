from pathlib import Path

from fastapi import Body, FastAPI, Header, HTTPException

app = FastAPI()
LOCALES = Path("/srv/app/locales")


class Catalog:
    def __init__(self, root: Path):
        self.root = root

    def save(self, language: str, content: str) -> int:
        candidate = (self.root / language).resolve()
        written = candidate.write_text(content, encoding="utf-8")
        if not candidate.is_relative_to(self.root.resolve()):
            raise HTTPException(403, "Forbidden")
        return written


@app.put("/i18n")
def update_messages(content: str = Body(...), x_language: str = Header("en.json")):
    return {"written": Catalog(LOCALES).save(x_language, content)}
