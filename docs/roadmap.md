# Roadmap

Open work on Kition Film, in order, from the feature catalogue (`features.yaml`). Each item names
where its detail lives.

1. **Prove the P0 features end to end:** `film.agent.premises`, `film.editor.effects-panel`, `film.timeline.transitions`, `film.timeline.by-hand`, `film.monitor.picture-by-hand`, `film.monitor.scrub`, `film.media.in-out`: each needs a case that shows it working in the editor and surviving save and reopen before it is `has`. Detail in [gaps.md](gaps.md).
2. **Then the P1 features:** `film.collab.drafts`, `film.file.recovery`, `film.file.projects`, `film.file.interchange`, `film.file.new-items`, `film.export.media`, `film.file.import`, `film.edit.history`, `film.edit.select-find`, `film.timeline.edit`, `film.trim.mode`, `film.sequence.manage`, `film.source.playhead`, `film.markers.in-out`, `film.clip.properties`, `film.multicam.edit`, `film.captions.edit`, `film.transcript.edit`, `film.graphics.template`, `film.graphics.titles`, `film.effects.keyframes`, `film.color.grade`, `film.audio.mixing`, `film.project.panel`, `film.media.management`, `film.audio.track-mixer`.
3. **Then the P2 features:** `film.export.presets`, `film.edit.labels`, `film.app.presets`, `film.app.shortcuts`.
4. **Keep the catalogue complete:** every new engine command joins a feature in `features.yaml` with a case.
