"""The app's own checks of its notification cards, on real windows."""

from app import App

with App(RV_SMOKE_CUSTOM_NOTIFICATIONS="1") as app:
    assert "all checks passed" in app.finished()
