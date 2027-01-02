//! Второе окно кода: соседние модули того же объекта и модули, открытые по имени.
use crate::{around, audit, project};
use serde_json::{Value, json};
use std::path::Path;

/// Модули внутри папки: путь от `root` с прямыми чертами.
fn modules(root: &Path, dir: &Path) -> Vec<String> {
    let mut l: Vec<String> = walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "bsl") && e.metadata().is_ok_and(|m| m.len() > 5))
        .filter_map(|e| Some(e.path().strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/")))
        .collect();
    // Сначала модули самого объекта, потом формы и команды.
    l.sort_by_key(|p| (p.contains("/Forms/") || p.contains("/Commands/"), p.clone()));
    l
}

/// Название модуля внешней обработки по пути внутри её описания.
fn part(rel: &str) -> String {
    let p: Vec<&str> = rel.split('/').collect();
    match p.iter().position(|x| *x == "Forms").and_then(|i| p.get(i + 1)) {
        Some(f) => format!("Форма {f}"),
        None => "Модуль объекта".into(),
    }
}

/// Другие модули того объекта, чей код открыт.
pub fn list(title: &str, file: &str, root: Option<&Path>) -> Value {
    if !file.is_empty() {
        let Some(o) = around::get(&around::folder(), file, root) else { return json!([]) };
        return json!(modules(&o.dir, &o.dir).into_iter().map(|p| json!([p, part(&p)])).collect::<Vec<_>>());
    }
    let object = title.split(": ").next().unwrap_or("");
    let Some((kind, name)) = object.rsplit_once(' ') else { return json!([]) };
    let kind = if kind == "Общий модуль" { "ОбщийМодуль" } else { kind };
    let (Some(root), Some(dir)) = (root, project::kinds().find(|k| k.1 == kind).map(|k| k.0)) else { return json!([]) };
    json!(modules(root, &root.join(dir).join(name)).into_iter().map(|p| { let t = audit::title(&p); json!([p, t]) }).filter(|v| v[1] != title).collect::<Vec<_>>())
}

pub fn open(path: &str, file: &str, root: Option<&Path>) -> Result<Value, String> {
    if file.is_empty() {
        return audit::open(root.ok_or("Укажите в настройках папку с выгрузкой конфигурации в файлы")?, path);
    }
    let o = around::get(&around::folder(), file, root).ok_or("Состав обработки не прочитан. Выберите файл заново кнопкой «Контекст»")?;
    if !path.ends_with(".bsl") {
        return Err("Это не модуль".into());
    }
    Ok(json!({"title": format!("{}: {}", o.object.name, part(path)), "text": project::read(&project::resolve(&o.dir, path)?)?.replace('\r', "")}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_siblings() {
        let _alone = crate::meta::tests::alone();
        let root = crate::meta::tests::sample("twin");
        for (p, t) in [("Documents/Заказ/Ext/ObjectModule.bsl", "Процедура А()\nКонецПроцедуры"), ("Documents/Заказ/Ext/ManagerModule.bsl", "Процедура Б()\nКонецПроцедуры"), ("Documents/Заказ/Forms/Форма/Ext/Form/Module.bsl", "Процедура В()\nКонецПроцедуры")] {
            std::fs::create_dir_all(root.join(p).parent().unwrap()).unwrap();
            std::fs::write(root.join(p), t).unwrap();
        }
        let l = list("Документ Заказ: Модуль объекта", "", Some(&root));
        assert_eq!(l, json!([["Documents/Заказ/Ext/ManagerModule.bsl", "Документ Заказ: Модуль менеджера"], ["Documents/Заказ/Forms/Форма/Ext/Form/Module.bsl", "Документ Заказ: Форма Форма"]]));
        assert!(open("Documents/Заказ/Ext/ManagerModule.bsl", "", Some(&root)).unwrap()["text"].as_str().unwrap().contains("Б()"));
        assert!(open("../x.bsl", "", Some(&root)).is_err());
        assert_eq!(list("Новый код", "", Some(&root)), json!([]));
        std::fs::remove_dir_all(root).unwrap();
    }
}
