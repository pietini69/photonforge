use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DsoType {
    Galaxy,
    EmissionNebula,
    ReflectionNebula,
    PlanetaryNebula,
    OpenCluster,
    GlobularCluster,
    SupernovaRemnant,
    Star,
    Planet,
}

impl DsoType {
    pub fn name_fi(&self) -> &'static str {
        match self {
            DsoType::Galaxy => "Galaksi",
            DsoType::EmissionNebula => "Emissiosumu (Kaasu)",
            DsoType::ReflectionNebula => "Heijastussumu (Pöly)",
            DsoType::PlanetaryNebula => "Planetaarinen sumu",
            DsoType::OpenCluster => "Avoin tähtijoukko",
            DsoType::GlobularCluster => "Pallomainen tähtijoukko",
            DsoType::SupernovaRemnant => "Supernovajäänne",
            DsoType::Star => "Tähti",
            DsoType::Planet => "Planeetta",
        }
    }

    pub fn icon(&self) -> &'static str {
        match self {
            DsoType::Galaxy => "🌀",
            DsoType::EmissionNebula => "🔴",
            DsoType::ReflectionNebula => "🔵",
            DsoType::PlanetaryNebula => "🟢",
            DsoType::OpenCluster => "✨",
            DsoType::GlobularCluster => "⚪",
            DsoType::SupernovaRemnant => "💥",
            DsoType::Star => "⭐",
            DsoType::Planet => "🪐",
        }
    }

    pub fn color_rgb(&self) -> (u8, u8, u8) {
        match self {
            DsoType::Galaxy => (240, 185, 110),
            DsoType::EmissionNebula => (255, 95, 110),
            DsoType::ReflectionNebula => (90, 195, 255),
            DsoType::PlanetaryNebula => (80, 240, 170),
            DsoType::OpenCluster => (185, 225, 255),
            DsoType::GlobularCluster => (235, 235, 215),
            DsoType::SupernovaRemnant => (255, 130, 210),
            DsoType::Star => (255, 255, 240),
            DsoType::Planet => (255, 220, 85),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CatalogObject {
    pub id: String,
    pub name: String,
    pub constellation: String,
    pub obj_type: DsoType,
    pub ra_deg: f64,
    pub dec_deg: f64,
    pub magnitude: f32,
    pub size_arcmin: f32,
    pub filter: &'static str,
}

impl CatalogObject {
    pub fn new(
        id: &str,
        name: &str,
        constellation: &str,
        obj_type: DsoType,
        ra_hours: f64,
        dec_deg: f64,
        magnitude: f32,
        size_arcmin: f32,
        filter: &'static str,
    ) -> Self {
        Self {
            id: id.to_string(),
            name: name.to_string(),
            constellation: constellation.to_string(),
            obj_type,
            ra_deg: ra_hours * 15.0,
            dec_deg,
            magnitude,
            size_arcmin,
            filter,
        }
    }
}

pub fn load_default_catalog() -> Vec<CatalogObject> {
    vec![
        // Premier astrophotography targets
        CatalogObject::new("M31", "Andromedan galaksi", "And", DsoType::Galaxy, 0.712, 41.27, 3.4, 190.0, "Laajakaista (IRC)"),
        CatalogObject::new("M42", "Orionin suuri kaasusumu", "Ori", DsoType::EmissionNebula, 5.590, -5.39, 4.0, 85.0, "Dual-Band / Laajakaista"),
        CatalogObject::new("M45", "Plejadit / Seulaset (Pleiades)", "Tau", DsoType::ReflectionNebula, 3.790, 24.11, 1.6, 110.0, "Laajakaista (Sininen)"),
        CatalogObject::new("M51", "Pyörregalaksi (Whirlpool Galaxy)", "CVn", DsoType::Galaxy, 13.498, 47.20, 8.4, 11.0, "Laajakaista (IRC)"),
        CatalogObject::new("M8", "Laguunisumu (Lagoon Nebula)", "Sgr", DsoType::EmissionNebula, 18.063, -24.38, 6.0, 90.0, "Dual-Band (Ha/[OIII])"),
        CatalogObject::new("M13", "Herkuleksen suuri tähtijoukko", "Her", DsoType::GlobularCluster, 16.695, 36.46, 5.8, 20.0, "Laajakaista (IRC)"),
        CatalogObject::new("M27", "Nostopainosumu (Dumbbell Nebula)", "Vul", DsoType::PlanetaryNebula, 19.993, 22.72, 7.5, 8.0, "Dual-Band ([OIII]/Ha)"),
        CatalogObject::new("M57", "Lyyran rengassumu (Ring Nebula)", "Lyr", DsoType::PlanetaryNebula, 18.893, 33.03, 8.8, 1.4, "Dual-Band ([OIII]/Ha)"),
        CatalogObject::new("M33", "Kolmion galaksi (Triangulum)", "Tri", DsoType::Galaxy, 1.564, 30.65, 5.7, 73.0, "Laajakaista / Ha"),
        CatalogObject::new("M81", "Boden galaksi", "UMa", DsoType::Galaxy, 9.927, 69.07, 6.9, 27.0, "Laajakaista (IRC)"),
        CatalogObject::new("M82", "Sikarigalaksi (M82)", "UMa", DsoType::Galaxy, 9.931, 69.68, 8.4, 11.0, "Dual-Band (Ha) / Laajakaista"),
        CatalogObject::new("M1", "Rapusumu (Crab Nebula)", "Tau", DsoType::SupernovaRemnant, 5.575, 22.01, 8.4, 6.0, "Dual-Band / Kapeakaista"),
        CatalogObject::new("M16", "Kotkasumu (Pillars of Creation)", "Ser", DsoType::EmissionNebula, 18.313, -13.80, 6.4, 35.0, "Dual-Band (Ha/[OIII])"),
        CatalogObject::new("M17", "Joutsensumu / Omega-sumu", "Sgr", DsoType::EmissionNebula, 18.347, -16.18, 6.0, 46.0, "Dual-Band (Ha/[OIII])"),
        CatalogObject::new("M20", "Trifid-sumu", "Sgr", DsoType::EmissionNebula, 18.043, -23.03, 6.3, 28.0, "Laajakaista / Dual-Band"),
        CatalogObject::new("M34", "M34 Avoin tähtijoukko", "Per", DsoType::OpenCluster, 2.701, 42.79, 5.5, 35.0, "Laajakaista (IRC)"),
        CatalogObject::new("M44", "Praesepe / Seimi (Beehive)", "Cnc", DsoType::OpenCluster, 8.673, 19.67, 3.7, 95.0, "Laajakaista (IRC)"),
        CatalogObject::new("M64", "Mustasilmägalaksi (Black Eye)", "Com", DsoType::Galaxy, 12.945, 21.68, 8.5, 10.0, "Laajakaista (IRC)"),
        CatalogObject::new("M101", "Tuulimyllygalaksi (Pinwheel)", "UMa", DsoType::Galaxy, 14.053, 54.35, 7.9, 29.0, "Laajakaista (IRC)"),
        CatalogObject::new("M104", "Sombrerogalaksi", "Vir", DsoType::Galaxy, 12.666, -11.62, 8.0, 9.0, "Laajakaista (IRC)"),
        CatalogObject::new("NGC 7000", "Pohjois-Amerikka -sumu", "Cyg", DsoType::EmissionNebula, 20.983, 44.53, 4.0, 120.0, "Dual-Band (Ha)"),
        CatalogObject::new("NGC 6960", "Länsiharsosumu (Witches Broom)", "Cyg", DsoType::SupernovaRemnant, 20.758, 30.72, 7.0, 70.0, "Dual-Band ([OIII]/Ha)"),
        CatalogObject::new("NGC 6992", "Itäharsosumu (Veil Eastern)", "Cyg", DsoType::SupernovaRemnant, 20.940, 31.72, 7.0, 60.0, "Dual-Band ([OIII]/Ha)"),
        CatalogObject::new("NGC 2237", "Ruususumu (Rosette Nebula)", "Mon", DsoType::EmissionNebula, 6.533, 4.95, 9.0, 80.0, "Dual-Band (Ha)"),
        CatalogObject::new("IC 434", "Hevosenpääsumu & Liekkisumu", "Ori", DsoType::EmissionNebula, 5.683, -2.46, 7.3, 60.0, "Dual-Band (Ha)"),
    ]
}
