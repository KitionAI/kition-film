//! Valid integral JSON numbers must resolve exactly as the handler does.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn integral_float_interpolation_ids_are_refused_for_an_agent() {
    for floating in [false, true] {
        for change in ["assigned", "selected", "name"] {
            let f = Fixture::new(2);
            let (sequence, basis) = f.inspect().await;
            let clips = v1(&sequence);
            let target = clips[0];
            let selected = clips[1];
            f.colleague(&[
                ("timeline.select", json!({"clips":[if change == "selected" {selected} else {target}],"linked":false})),
                if change == "name" {
                    ("clip.rename", json!({"clip":target,"name":"Colleague"}))
                } else {
                    ("clip.setTimeInterpolation", json!({"clip":if change == "assigned" {target} else {selected},"mode":"frameBlending"}))
                },
            ]);
            let _ = f.inspect().await;
            let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
            f.kits
                .execute(
                    kition_kits::Caller::User,
                    view.kit_id,
                    &view.document_id,
                    "timeline.select",
                    json!({"clips":[selected],"linked":false}).as_object().unwrap().clone(),
                )
                .await
                .unwrap();
            let number = if floating { json!(target as f64) } else { json!(target) };
            let before = std::fs::read(f.file()).unwrap();
            let error = f
                .refused(
                    "run",
                    json!({"basis":basis,"steps":[{"command":"clip.setTimeInterpolation","params":{"clip":number,"mode":"opticalFlow"}}]}),
                )
                .await;
            assert_eq!(error["error"]["code"], "unknown-command", "floating={floating}/{change}: {error}");
            assert!(error["error"]["message"].as_str().is_some_and(|message| message.contains("use clip.set {ids")), "{error}");
            assert_eq!(std::fs::read(f.file()).unwrap(), before);
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn explicit_integral_float_dimensions_of_an_offline_file_are_refused_for_an_agent() {
    for floating in [false, true] {
        for change in ["width", "name"] {
            let f = Fixture::new(1);
            let (_, basis) = f.inspect().await;
            f.colleague(&[("sequence.settings", if change == "width" { json!({"width":800}) } else { json!({"name":"Unrelated"}) })]);
            let params = if floating {
                json!({"name":"Explicit","width":640.0,"height":360.0,"fps":25,"duration":254016000000_i64,"audio":false})
            } else {
                json!({"name":"Explicit","width":640,"height":360,"fps":25,"duration":254016000000_i64,"audio":false})
            };
            let before = std::fs::read(f.file()).unwrap();
            let error = f.refused("run", json!({"basis":basis,"steps":[{"command":"item.newOfflineFile","params":params}]})).await;
            assert_eq!(error["error"]["code"], "unknown-command", "floating={floating}/{change}: {error}");
            assert!(
                error["error"]["message"].as_str().is_some_and(|message| message.contains("use item.newColorMatte {color, duration?}")),
                "{error}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), before);
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn integral_float_dimensions_with_motion_scaling_are_refused_for_an_agent() {
    for floating in [false, true] {
        for related in [true, false] {
            let f = Fixture::new(4);
            let (sequence, basis) = f.inspect().await;
            let clip = v1(&sequence)[3];
            f.colleague(&[if related {
                ("effect.setParam", json!({"clip":clip,"effect":"motion","param":"scale","value":0.75}))
            } else {
                ("clip.rename", json!({"clip":clip,"name":"Unrelated"}))
            }]);
            let dimensions = if floating {
                json!({"width":640.0,"height":360.0,"scaleMotion":true})
            } else {
                json!({"width":640,"height":360,"scaleMotion":true})
            };
            let before = std::fs::read(f.file()).unwrap();
            let error = f.refused("run", json!({"basis":basis,"steps":[{"command":"sequence.settings","params":dimensions}]})).await;
            assert_eq!(error["error"]["code"], "invalid-params", "floating={floating}/related={related}: {error}");
            assert!(
                error["error"]["message"].as_str().is_some_and(|message| message.contains("write it as sequence.settings {frameRate?, height?, id,")),
                "{error}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), before);
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn integral_float_clip_ids_of_a_rename_are_refused_for_an_agent() {
    for floating in [false, true] {
        for related in [true, false] {
            let f = Fixture::new(2);
            let (sequence, basis) = f.inspect().await;
            let clips = v1(&sequence);
            let target = clips[0];
            let selected = clips[1];
            f.colleague(&[("clip.rename", json!({"clip":if related { target } else { selected },"name":"Colleague"}))]);
            // Preserve the same unrelated selection after the pinned SDK's
            // refresh; this case isolates numeric resolution from lost state.
            let _ = f.inspect().await;
            let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
            f.kits
                .execute(
                    kition_kits::Caller::User,
                    view.kit_id,
                    &view.document_id,
                    "timeline.select",
                    json!({"clips":[selected],"linked":false}).as_object().unwrap().clone(),
                )
                .await
                .unwrap();
            let number = if floating { json!(target as f64) } else { json!(target) };
            let before = std::fs::read(f.file()).unwrap();
            let error = f.refused("run", json!({"basis":basis,"steps":[{"command":"clip.rename","params":{"clip":number,"name":"Agent"}}]})).await;
            assert_eq!(error["error"]["code"], "unknown-command", "floating={floating}/related={related}: {error}");
            assert!(error["error"]["message"].as_str().is_some_and(|message| message.contains("use clip.set {ids")), "{error}");
            assert_eq!(std::fs::read(f.file()).unwrap(), before);
            f.shutdown().await;
        }
    }
}
