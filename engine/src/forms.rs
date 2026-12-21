use crate::Lexicon;

const IRREGULAR: &[&[&str]] = &[
    &["be", "am", "is", "are", "was", "were", "been", "being"],
    &["have", "has", "had", "having"],
    &["do", "does", "did", "done", "doing"],
    &["go", "goes", "went", "gone", "going"],
    &["say", "says", "said", "saying"],
    &["make", "makes", "made", "making"],
    &["get", "gets", "got", "gotten", "getting"],
    &["know", "knows", "knew", "known", "knowing"],
    &["think", "thinks", "thought", "thinking"],
    &["take", "takes", "took", "taken", "taking"],
    &["see", "sees", "saw", "seen", "seeing"],
    &["come", "comes", "came", "coming"],
    &["give", "gives", "gave", "given", "giving"],
    &["find", "finds", "found", "finding"],
    &["tell", "tells", "told", "telling"],
    &["become", "becomes", "became", "becoming"],
    &["leave", "leaves", "left", "leaving"],
    &["feel", "feels", "felt", "feeling"],
    &["bring", "brings", "brought", "bringing"],
    &["begin", "begins", "began", "begun", "beginning"],
    &["keep", "keeps", "kept", "keeping"],
    &["hold", "holds", "held", "holding"],
    &["write", "writes", "wrote", "written", "writing"],
    &["stand", "stands", "stood", "standing"],
    &["hear", "hears", "heard", "hearing"],
    &["mean", "means", "meant", "meaning"],
    &["meet", "meets", "met", "meeting"],
    &["run", "runs", "ran", "running"],
    &["pay", "pays", "paid", "paying"],
    &["sit", "sits", "sat", "sitting"],
    &["speak", "speaks", "spoke", "spoken", "speaking"],
    &["lose", "loses", "lost", "losing"],
    &["send", "sends", "sent", "sending"],
    &["build", "builds", "built", "building"],
    &["understand", "understands", "understood", "understanding"],
    &["buy", "buys", "bought", "buying"],
    &["eat", "eats", "ate", "eaten", "eating"],
    &["drink", "drinks", "drank", "drunk", "drinking"],
    &["drive", "drives", "drove", "driven", "driving"],
    &["choose", "chooses", "chose", "chosen", "choosing"],
    &["break", "breaks", "broke", "broken", "breaking"],
    &["forget", "forgets", "forgot", "forgotten", "forgetting"],
    &["sleep", "sleeps", "slept", "sleeping"],
    &["teach", "teaches", "taught", "teaching"],
    &["catch", "catches", "caught", "catching"],
    &["fight", "fights", "fought", "fighting"],
    &["sell", "sells", "sold", "selling"],
    &["win", "wins", "won", "winning"],
    &["fall", "falls", "fell", "fallen", "falling"],
    &["grow", "grows", "grew", "grown", "growing"],
    &["draw", "draws", "drew", "drawn", "drawing"],
    &["fly", "flies", "flew", "flown", "flying"],
    &["swim", "swims", "swam", "swum", "swimming"],
    &["sing", "sings", "sang", "sung", "singing"],
    &["wear", "wears", "wore", "worn", "wearing"],
    &["throw", "throws", "threw", "thrown", "throwing"],
    &["show", "shows", "showed", "shown", "showing"],
    &["spend", "spends", "spent", "spending"],
    &["lend", "lends", "lent", "lending"],
    &["feed", "feeds", "fed", "feeding"],
    &["lead", "leads", "led", "leading"],
    &["ride", "rides", "rode", "ridden", "riding"],
    &["rise", "rises", "rose", "risen", "rising"],
    &["hide", "hides", "hid", "hidden", "hiding"],
    &["shake", "shakes", "shook", "shaken", "shaking"],
    &["steal", "steals", "stole", "stolen", "stealing"],
    &["wake", "wakes", "woke", "woken", "waking"],
    &["child", "children"],
    &["man", "men"],
    &["woman", "women"],
    &["person", "people"],
    &["foot", "feet"],
    &["tooth", "teeth"],
    &["mouse", "mice"],
];

pub fn forms_of(lexicon: &Lexicon, word: &str) -> Vec<String> {
    if let Some(row) = IRREGULAR.iter().find(|row| row.contains(&word)) {
        return row
            .iter()
            .filter(|w| **w != word)
            .map(|w| w.to_string())
            .collect();
    }
    let mut stems = vec![word.to_string()];
    for (ending, back) in [
        ("ies", "y"),
        ("ied", "y"),
        ("es", ""),
        ("s", ""),
        ("ed", ""),
        ("ed", "e"),
        ("ing", ""),
        ("ing", "e"),
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && stem.len() >= 2
        {
            stems.push(format!("{stem}{back}"));
        }
    }
    let mut forms: Vec<String> = Vec::new();
    for stem in stems.iter().filter(|s| lexicon.english(s).is_some()) {
        let (y_stem, e_stem) = (stem.strip_suffix('y'), stem.strip_suffix('e'));
        forms.push(stem.clone());
        forms.push(match y_stem {
            Some(y) if !y.ends_with(['a', 'e', 'o', 'u']) => format!("{y}ies"),
            _ if stem.ends_with(['s', 'x', 'z'])
                || stem.ends_with("ch")
                || stem.ends_with("sh") =>
            {
                format!("{stem}es")
            }
            _ => format!("{stem}s"),
        });
        forms.push(match (y_stem, e_stem) {
            (Some(y), _) if !y.ends_with(['a', 'e', 'o', 'u']) => format!("{y}ied"),
            (_, Some(_)) => format!("{stem}d"),
            _ => format!("{stem}ed"),
        });
        forms.push(match e_stem {
            Some(e) if !stem.ends_with("ee") => format!("{e}ing"),
            _ => format!("{stem}ing"),
        });
    }
    forms.sort();
    forms.dedup();
    forms.retain(|f| f != word && lexicon.english(f).is_some());
    forms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_other_forms_of_a_word() {
        let lexicon = Lexicon::bundled();
        let go = forms_of(&lexicon, "went");
        assert!(go.contains(&"go".to_string()) && go.contains(&"gone".to_string()));
        let walk = forms_of(&lexicon, "walks");
        for form in ["walk", "walked", "walking"] {
            assert!(walk.contains(&form.to_string()), "{walk:?}");
        }
        assert!(forms_of(&lexicon, "tries").contains(&"tried".to_string()));
        assert!(forms_of(&lexicon, "make").contains(&"makes".to_string()));
    }
}
