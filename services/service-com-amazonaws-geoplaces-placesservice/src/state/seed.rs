// SPDX-License-Identifier: CC0-1.0

//! The seeded catalog this service answers every operation from.

use super::*;

/// Build the catalog: a deterministic set of places spanning the administrative
/// hierarchy (country, region, sub-region, locality, district) down to points of
/// interest and point addresses, across several countries and regions, with and
/// without categories, food types, business chains, contacts, opening hours,
/// access points and time zones.
///
/// What the catalog has to COVER follows from what the operations are asked:
///
/// * Landmarks and addresses in more than one country and region, because Geocode
///   "converts a textual address or place into geographic coordinates" over AWS's
///   own global place data, and a query for a landmark is answered from it.
/// * HOMONYMOUS names in different countries (Paris, France and Paris, Texas), so
///   `Filter.IncludeCountries` — documented as the way to disambiguate — has an
///   in-country match to SELECT and not only matches to exclude.
/// * A record at every level the model's `PlaceType` enum names, because
///   `Filter.IncludePlaceTypes` selects among them and a structured query resolves
///   at the granularity of the component it supplies ([`COMPONENT_GRANULARITY`]).
/// * A main street address with SECONDARY addresses inside it, because
///   `SecondaryAddresses` reports "all secondary addresses that are associated
///   with a main address" and `MainAddress` the other way round, which only a
///   building the data holds several addresses of can answer.
/// * Street CROSSINGS on streets the catalog addresses places along, because
///   `Intersections` reports "all Intersections that are near the provided
///   address" and only a record of the crossing itself can answer that.
/// * SEVERAL places per business chain and per category inside one area, so a page
///   of N results and a category search have something to fill them with.
/// * A RETAIL CHAIN and the CUISINES a filter names beyond coffee — fuel stations
///   of one brand, restaurants of a common food type — because
///   `Filter.IncludeBusinessChains`, `$IncludeFoodTypes` and `$IncludeCategories`
///   select on what the places carry, so a dimension the data holds for one trade
///   alone leaves every other filter with nothing to select and its exclusion half
///   unreachable.
/// * A DENSE block held at point-address granularity, because ReverseGeocode's
///   `MaxResults` ("Default value: 1") can only report several candidates where the
///   data holds several addresses around the queried point.
/// * Places at VARIED distances around each anchor position, so a `QueryRadius`
///   selects between them rather than returning the same handful at every radius.
/// * The positions the operations are expected to resolve, because ReverseGeocode
///   answers out of the places that stand AT the queried point and the crossings
///   standing near them, and out of nothing else.
/// * A disputed territory, whose attribution a `PoliticalView` changes.
///
/// The catalog holds no place at postal-code granularity, so a structured
/// postal-code query answers with no items rather than with a place of the wrong
/// granularity.
///
/// The records carry the place data's OWN values, not prettified ones: a place with
/// real area carries the box that encloses it ([`PlaceRecord::with_map_view`]),
/// which is neither square nor centred on the place's position; a store of a
/// business chain is titled with the brand name as the data writes it, in the
/// chain's upper-case brand form, while an independent business keeps its own
/// name; and a street address carries the postal code the data holds for that
/// delivery segment, which in the United States is a ZIP+4 where the data has the
/// add-on and the five-digit code where it does not.
///
/// Each record is ONE place: its `Position` is the WGS 84 coordinate of the street
/// address the record carries, so the `Distance` an operation measures to it (and
/// the ranking that distance decides) names the place its `Address` names. A
/// business chain is therefore seeded with the branches that really stand around
/// each anchor the catalog covers — leaving one out, or placing one off the street
/// it is addressed on, would rank a different place at that distance.
///
/// The category ids and names are this catalog's own, drawn from the register of
/// supported Category IDs this service recognises ([`SUPPORTED_CATEGORY_IDS`]): the
/// model carries no enumeration of AWS's place categories, only the `Category`
/// structure shape.
pub(super) fn seed_catalog() -> ComAmazonawsGeoplacesPlacesserviceState {
    // --- United States ------------------------------------------------------
    let washington = us_area(
        "DC",
        "District of Columbia",
        bare_sub_region("District of Columbia"),
        "Washington",
        "20001",
    );
    let seattle = us_area("WA", "Washington", county("King"), "Seattle", "98104");
    let san_francisco = us_area(
        "CA",
        "California",
        county("San Francisco"),
        "San Francisco",
        "94103",
    );
    let new_york = us_area("NY", "New York", county("New York"), "New York", "10007");
    // The US homonym of Paris, France: a different country's place of the same
    // name, which is what an `IncludeCountries` filter is documented to pick out.
    let paris_texas = us_area("TX", "Texas", county("Lamar"), "Paris", "75460");

    // --- France -------------------------------------------------------------
    let paris = AddressRecord {
        country_code2: "FR".to_string(),
        country_code3: "FRA".to_string(),
        country_name: "France".to_string(),
        region_code: "IDF".to_string(),
        region_name: "Ile-de-France".to_string(),
        sub_region_name: "Paris".to_string(),
        sub_region_division: String::new(),
        locality: "Paris".to_string(),
        postal_code: "75001".to_string(),
        language: "fr".to_string(),
        ..washington.clone()
    };

    // --- Ukraine, and the territory a political view reattributes ------------
    //
    // An entry's own text is written in the entry's own LANGUAGE — "the default
    // language for the entry" a request's `Language` falls back to — and the other
    // languages it is held in are variants beside it.
    let ukraine = AddressRecord {
        country_code2: "UA".to_string(),
        country_code3: "UKR".to_string(),
        country_name: "Україна".to_string(),
        region_code: String::new(),
        region_name: String::new(),
        sub_region_name: String::new(),
        sub_region_division: String::new(),
        locality: String::new(),
        postal_code: String::new(),
        language: "uk".to_string(),
        names_by_language: names_in(&[(
            "en",
            AddressNames {
                country_name: Some("Ukraine".to_string()),
                ..AddressNames::default()
            },
        )]),
        ..washington.clone()
    };
    // Crimea as the default (Ukrainian) view attributes it, and as the Russian
    // political view does: "the political view applies to the results of the
    // request to represent unresolved territorial claims through the point of
    // view of the specified country" (`CountryCode`). The claim is unresolved over
    // the administrative hierarchy as well as over the country: each view files the
    // territory under the divisions that view's own administration gives it.
    let crimea_ukraine = AddressRecord {
        // ISO 3166-2:UA assigns `UA-43` to the Autonomous Republic of Crimea; the
        // territory is a first-level division with no region ABOVE it, so the
        // region carries the code alone and the sub-region carries its name.
        region_code: "43".to_string(),
        sub_region_name: "Автономна Республіка Крим".to_string(),
        names_by_language: names_in(&[(
            "en",
            AddressNames {
                country_name: Some("Ukraine".to_string()),
                sub_region_name: Some("Autonomous Republic of Crimea".to_string()),
                ..AddressNames::default()
            },
        )]),
        ..ukraine.clone()
    };
    let crimea_russia = AddressRecord {
        country_code2: "RU".to_string(),
        country_code3: "RUS".to_string(),
        country_name: "Россия".to_string(),
        region_code: "CR".to_string(),
        region_name: "Южный федеральный округ".to_string(),
        sub_region_name: "Республика Крым".to_string(),
        language: "ru".to_string(),
        names_by_language: names_in(&[(
            "en",
            AddressNames {
                country_name: Some("Russia".to_string()),
                region_name: Some("Southern Federal District".to_string()),
                sub_region_name: Some("Republic of Crimea".to_string()),
                ..AddressNames::default()
            },
        )]),
        ..crimea_ukraine.clone()
    };
    // A settlement inside one of those territories, named in the attribution's own
    // language and in English: `(name, English name)`.
    let locality_of = |area: &AddressRecord, locality: (&str, &str), postal_code: &str| {
        let mut names_by_language = area.names_by_language.clone();
        if let Some(english) = names_by_language.get_mut("en") {
            english.locality = Some(locality.1.to_string());
        }
        AddressRecord {
            locality: locality.0.to_string(),
            postal_code: postal_code.to_string(),
            names_by_language,
            ..area.clone()
        }
    };
    let simferopol_ukraine = locality_of(&crimea_ukraine, ("Сімферополь", "Simferopol"), "95000");
    let simferopol_russia = locality_of(&crimea_russia, ("Симферополь", "Simferopol"), "95000");
    // The raion the recorded fixture's position sits in: a settlement-level
    // division, which is the finest place the catalog holds over that territory.
    // A raion is RURAL — its extent covers a cluster of villages rather than one
    // built-up area, so a position tens of kilometres from its centre is still
    // inside it.
    let pervomaiske_ukraine = locality_of(
        &crimea_ukraine,
        ("Первомайський район", "Pervomaiske Raion"),
        "96300",
    );
    let pervomaiske_russia = locality_of(
        &crimea_russia,
        ("Первомайский район", "Pervomaiske Raion"),
        "296300",
    );

    // The administrative levels above a locality name no settlement of their own.
    let sub_region_of = |area: &AddressRecord| AddressRecord {
        locality: String::new(),
        postal_code: String::new(),
        ..area.clone()
    };
    let above_locality = |area: &AddressRecord| AddressRecord {
        sub_region_name: String::new(),
        sub_region_division: String::new(),
        ..sub_region_of(area)
    };
    let above_region = |area: &AddressRecord| AddressRecord {
        region_code: String::new(),
        region_name: String::new(),
        ..above_locality(area)
    };
    let united_states = above_region(&washington);
    let france = above_region(&paris);

    let eastern = EASTERN;
    let pacific = PACIFIC;
    let central_european = CENTRAL_EUROPEAN;

    let mut places = vec![
        PlaceRecord::new(
            "White House",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-77.036_560, 38.897_957],
            AddressRecord {
                postal_code: "20500".to_string(),
                street: Some("Pennsylvania Ave NW".to_string()),
                address_number: Some("1600".to_string()),
                ..washington.clone()
            },
        )
        .with_categories(&[
            ("tourist_attraction", "Tourist Attraction"),
            ("government_office", "Government Office"),
        ])
        .with_contacts(&["+1 202-456-1111"], &["https://www.whitehouse.gov"])
        // The third-party suppliers that carry this place too, each with the id it
        // is filed under in that supplier's own system
        // ([`CrossReferenceRecord`]). The supplier names are the ones
        // `CrossReference$Source` gives as its examples ("for example, Yelp or
        // TripAdvisor"), and each id is written in the form that supplier spells
        // its own ids in. A place no supplier reference is recorded for carries
        // none, which most of this catalog does.
        .with_cross_references(&[("TripAdvisor", "g28970-d104020")])
        .with_opening_hours(&["Tue-Sat: 08:00 - 12:30"])
        .with_access_points(&[[-77.036_560, 38.897_100]])
        .in_time_zone(eastern),
        PlaceRecord::new(
            "1600 Pennsylvania Avenue NW",
            PLACE_TYPE_POINT_ADDRESS,
            [-77.036_530, 38.897_680],
            AddressRecord {
                postal_code: "20500".to_string(),
                street: Some("Pennsylvania Ave NW".to_string()),
                address_number: Some("1600".to_string()),
                ..washington.clone()
            },
        )
        .with_access_points(&[[-77.036_530, 38.897_600]])
        .in_time_zone(eastern),
        PlaceRecord::new(
            "National Air and Space Museum",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-77.019_912, 38.888_100],
            AddressRecord {
                postal_code: "20560".to_string(),
                street: Some("Independence Ave SW".to_string()),
                address_number: Some("600".to_string()),
                ..washington.clone()
            },
        )
        .with_categories(&[("museum", "Museum"), ("tourist_attraction", "Tourist Attraction")])
        .with_contacts(&["+1 202-633-2214"], &["https://airandspace.si.edu"])
        .with_cross_references(&[("TripAdvisor", "g28970-d106092")])
        .with_opening_hours(&["Mon-Sun: 10:00 - 17:30"])
        .in_time_zone(eastern),
        PlaceRecord::new(
            "Lincoln Memorial",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-77.050_143, 38.889_248],
            AddressRecord {
                postal_code: "20037".to_string(),
                street: Some("Lincoln Memorial Cir NW".to_string()),
                address_number: Some("2".to_string()),
                ..washington.clone()
            },
        )
        .with_categories(&[("monument", "Monument"), ("tourist_attraction", "Tourist Attraction")])
        .in_time_zone(eastern),
        PlaceRecord::new(
            "Founding Farmers",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-77.044_230, 38.900_800],
            AddressRecord {
                postal_code: "20006".to_string(),
                street: Some("Pennsylvania Ave NW".to_string()),
                address_number: Some("1924".to_string()),
                ..washington.clone()
            },
        )
        .with_categories(&[("restaurant", "Restaurant")])
        // A food type whose name is more than one word, so the catalog exercises
        // the difference between a `FoodType`'s reported `LocalizedName` and the
        // `Id` reported beside it ([`food_type_id`]).
        .with_food_types(&["American", "Farm to Table"])
        .with_contacts(&["+1 202-822-8783"], &["https://www.wearefoundingfarmers.com"])
        .with_cross_references(&[("Yelp", "founding-farmers-washington")])
        .with_opening_hours(&["Mon-Fri: 11:00 - 22:00", "Sat-Sun: 09:00 - 22:00"])
        .in_time_zone(eastern),
        PlaceRecord::new(
            "Washington",
            PLACE_TYPE_LOCALITY,
            [-77.036_871, 38.907_192],
            washington.clone(),
        )
        .with_map_view([-77.119_76, 38.791_65, -76.909_40, 38.995_55])
        .in_time_zone(eastern),
        PlaceRecord::new(
            "Space Needle",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.349_358, 47.620_506],
            AddressRecord {
                postal_code: "98109".to_string(),
                street: Some("Broad St".to_string()),
                address_number: Some("400".to_string()),
                district: Some("Lower Queen Anne".to_string()),
                ..seattle.clone()
            },
        )
        .with_categories(&[
            ("tourist_attraction", "Tourist Attraction"),
            ("observation_deck", "Observation Deck"),
        ])
        .with_contacts(&["+1 206-905-2100"], &["https://www.spaceneedle.com"])
        // A place several suppliers carry: the references are reported in the order
        // the data records them.
        .with_cross_references(&[
            ("TripAdvisor", "g60878-d103372"),
            ("Yelp", "space-needle-seattle"),
        ])
        .with_opening_hours(&["Mon-Sun: 09:00 - 22:00"])
        .with_access_points(&[[-122.349_200, 47.620_300]])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "400 Broad Street",
            PLACE_TYPE_POINT_ADDRESS,
            [-122.349_300, 47.620_400],
            AddressRecord {
                postal_code: "98109".to_string(),
                street: Some("Broad St".to_string()),
                address_number: Some("400".to_string()),
                district: Some("Lower Queen Anne".to_string()),
                ..seattle.clone()
            },
        )
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Pike Place Market",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.340_810, 47.608_849],
            AddressRecord {
                postal_code: "98101".to_string(),
                street: Some("Pike St".to_string()),
                address_number: Some("85".to_string()),
                district: Some("Downtown".to_string()),
                ..seattle.clone()
            },
        )
        .with_categories(&[("market", "Market"), ("tourist_attraction", "Tourist Attraction")])
        .with_contacts(&["+1 206-682-7453"], &["https://www.pikeplacemarket.org"])
        .with_cross_references(&[("Yelp", "pike-place-market-seattle")])
        .with_opening_hours(&["Mon-Sun: 09:00 - 18:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "STARBUCKS RESERVE ROASTERY",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.327_290, 47.614_040],
            AddressRecord {
                postal_code: "98101".to_string(),
                street: Some("Pike St".to_string()),
                address_number: Some("1124".to_string()),
                district: Some("Capitol Hill".to_string()),
                ..seattle.clone()
            },
        )
        .with_categories(&[("coffee_shop", "Coffee Shop"), ("restaurant", "Restaurant")])
        .with_food_types(&["Coffee"])
        .with_business_chains(&["Starbucks"])
        .with_contacts(&["+1 206-624-0173"], &["https://www.starbucksreserve.com"])
        .with_cross_references(&[("Yelp", "starbucks-reserve-roastery-seattle")])
        .with_opening_hours(&["Mon-Sun: 07:00 - 21:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Seattle",
            PLACE_TYPE_LOCALITY,
            [-122.329_45, 47.603_57],
            seattle.clone(),
        )
        // The handle the place data carries for this locality.
        .with_place_id(
            "AQAAADgAS4dlANlTcJAwxzkQeY4KmDsNP_-mbI9KgIrdgBJy84gfbsSLbZGuZFNi0t5RW4yDS2sWLBA3xaF0T_lgjPYHVrFMDllob_vUqyz9hUkyF68F5Y5-4DE66Q",
        )
        .with_map_view([-122.436_13, 47.495_58, -122.236_48, 47.734_16])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Tour Eiffel",
            PLACE_TYPE_POINT_OF_INTEREST,
            [2.294_481, 48.858_370],
            AddressRecord {
                postal_code: "75007".to_string(),
                street: Some("Av. Anatole France".to_string()),
                address_number: Some("5".to_string()),
                district: Some("7e Arrondissement".to_string()),
                ..paris.clone()
            },
        )
        .with_alternate_names(&["La Tour Eiffel"])
        // The landmark's name as other languages write it: a query naming it by
        // any of them is answered under the name it used.
        .with_localized_titles(&[
            ("en", "Eiffel Tower"),
            ("de", "Eiffelturm"),
            ("es", "Torre Eiffel"),
        ])
        .with_categories(&[
            ("tourist_attraction", "Tourist Attraction"),
            ("monument", "Monument"),
        ])
        .with_contacts(&["+33 892 70 12 39"], &["https://www.toureiffel.paris"])
        .with_cross_references(&[("TripAdvisor", "g187147-d188151")])
        .with_opening_hours(&["Mon-Sun: 09:30 - 23:45"])
        .with_access_points(&[[2.294_400, 48.858_000]])
        .in_time_zone(central_european),
        PlaceRecord::new(
            "Paris",
            PLACE_TYPE_LOCALITY,
            [2.352_222, 48.856_613],
            paris.clone(),
        )
        .with_map_view([2.224_20, 48.815_57, 2.469_92, 48.902_15])
        .in_time_zone(central_european),
        // The administrative levels a structured query resolves at: a district, a
        // sub-region (county), the regions (states) and the countries.
        PlaceRecord::new(
            "Capitol Hill",
            PLACE_TYPE_DISTRICT,
            [-122.312_440, 47.623_100],
            AddressRecord {
                district: Some("Capitol Hill".to_string()),
                postal_code: "98102".to_string(),
                ..seattle.clone()
            },
        )
        .with_map_view([-122.327_20, 47.609_00, -122.303_00, 47.641_80])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "King County",
            PLACE_TYPE_SUB_REGION,
            [-121.837_000, 47.491_000],
            AddressRecord {
                locality: String::new(),
                postal_code: String::new(),
                ..seattle.clone()
            },
        )
        .with_map_view([-122.541_00, 47.077_60, -121.065_60, 47.780_40])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Washington",
            PLACE_TYPE_REGION,
            [-120.740_135, 47.751_076],
            AddressRecord {
                sub_region_name: String::new(),
                locality: String::new(),
                postal_code: String::new(),
                ..seattle.clone()
            },
        )
        .with_map_view([-124.848_97, 45.543_54, -116.915_99, 49.002_49])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "District of Columbia",
            PLACE_TYPE_REGION,
            [-77.016_389, 38.904_722],
            AddressRecord {
                sub_region_name: String::new(),
                locality: String::new(),
                postal_code: String::new(),
                ..washington.clone()
            },
        )
        .with_map_view([-77.119_76, 38.791_65, -76.909_40, 38.995_55])
        .in_time_zone(eastern),
        PlaceRecord::new(
            "Ile-de-France",
            PLACE_TYPE_REGION,
            [2.521_000, 48.849_000],
            AddressRecord {
                sub_region_name: String::new(),
                locality: String::new(),
                postal_code: String::new(),
                ..paris.clone()
            },
        )
        .with_map_view([1.446_10, 48.120_30, 3.559_20, 49.241_20])
        .in_time_zone(central_european),
        PlaceRecord::new(
            "United States",
            PLACE_TYPE_COUNTRY,
            [-98.579_500, 39.828_300],
            united_states,
        )
        .with_map_view([-124.784_40, 24.396_30, -66.885_44, 49.384_36]),
        PlaceRecord::new(
            "France",
            PLACE_TYPE_COUNTRY,
            [2.209_667, 46.232_193],
            france,
        )
        .with_map_view([-5.142_22, 41.333_00, 9.561_56, 51.089_00]),
    ];

    // --- Washington DC: a second city with a coffee shop, so a category search
    // --- is not answered out of one city alone.
    places.push(
        PlaceRecord::new(
            "COMPASS COFFEE",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-77.021_100, 38.902_500],
            street_in(&washington, "1535", "7th St NW", "20001", Some("Shaw")),
        )
        .with_categories(&[("coffee_shop", "Coffee Shop")])
        .with_food_types(&["Coffee"])
        .with_business_chains(&["Compass Coffee"])
        .with_contacts(&["+1 202-838-3139"], &["https://www.compasscoffee.com"])
        .with_opening_hours(&["Mon-Sun: 07:00 - 19:00"])
        .in_time_zone(eastern),
    );

    // --- Seattle: density. Three records sit within 40 m of the Space Needle and
    // --- two more between 40 m and 85 m, so widening a `QueryRadius` selects
    // --- between them; five coffee shops sit inside downtown and two outside it,
    // --- so a `BoundingBox` does too; and the chain has several stores at varied
    // --- distances from the Seattle Center, so a distance-ranked page of N
    // --- results holds the N nearest branches.
    places.extend([
        PlaceRecord::new(
            "Seattle Center Monorail",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.349_780, 47.620_600],
            street_in(
                &seattle,
                "370",
                "Thomas St",
                "98109",
                Some("Lower Queen Anne"),
            ),
        )
        .with_alternate_names(&["Seattle Center Monorail Station"])
        .with_categories(&[("transit_station", "Transit Station")])
        .with_opening_hours(&["Mon-Sun: 07:30 - 23:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Chihuly Garden and Glass",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.350_245, 47.620_400],
            street_in(
                &seattle,
                "305",
                "Harrison St",
                "98109",
                Some("Lower Queen Anne"),
            ),
        )
        .with_categories(&[("museum", "Museum"), ("tourist_attraction", "Tourist Attraction")])
        .with_contacts(&["+1 206-753-4940"], &["https://www.chihulygardenandglass.com"])
        .with_opening_hours(&["Mon-Sun: 10:00 - 19:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Seattle Center Armory",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.349_600, 47.621_200],
            street_in(
                &seattle,
                "305",
                "Harrison St",
                "98109",
                Some("Lower Queen Anne"),
            ),
        )
        .with_categories(&[("food_court", "Food Court")])
        .with_opening_hours(&["Mon-Sun: 07:00 - 21:00"])
        .in_time_zone(pacific),
        // The chain's stores around the Seattle Center, each under the BRAND NAME
        // the place data writes, with the ZIP+4 of the delivery segment its street
        // address sits on where the data carries one.
        PlaceRecord::new(
            "STARBUCKS",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.347_26, 47.624_72],
            street_in(
                &seattle,
                "500",
                "Mercer St",
                "98109-4654",
                Some("Lower Queen Anne"),
            ),
        )
        .with_categories(&[("coffee_shop", "Coffee Shop")])
        .with_food_types(&["Coffee"])
        .with_business_chains(&["Starbucks"])
        .with_contacts(&["+1 206-298-3034"], &["https://www.starbucks.com"])
        .with_opening_hours(&["Mon-Sun: 05:00 - 20:30"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "STARBUCKS",
            PLACE_TYPE_POINT_OF_INTEREST,
            // Terry Ave N, in South Lake Union: the store sits on the avenue its
            // address names, one block east of Westlake Ave N.
            [-122.336_95, 47.622_87],
            street_in(
                &seattle,
                "442",
                "Terry Ave N",
                "98109-5210",
                Some("South Lake Union"),
            ),
        )
        .with_categories(&[("coffee_shop", "Coffee Shop")])
        .with_food_types(&["Coffee"])
        .with_business_chains(&["Starbucks"])
        .with_contacts(&["+1 206-624-4521"], &["https://www.starbucks.com"])
        .with_opening_hours(&["Mon-Fri: 05:30 - 18:00"])
        .in_time_zone(pacific),
        // The branch in Belltown, on 7th Ave at Virginia St: the chain's store
        // between the Seattle Center and downtown, so the ladder of branches
        // around the Center has no gap between the South Lake Union store and
        // the ones in the retail core.
        PlaceRecord::new(
            "STARBUCKS",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.338_22, 47.615_23],
            street_in(
                &seattle,
                "2011",
                "7th Ave",
                "98121-2601",
                Some("Belltown"),
            ),
        )
        .with_categories(&[("coffee_shop", "Coffee Shop")])
        .with_food_types(&["Coffee"])
        .with_business_chains(&["Starbucks"])
        .with_opening_hours(&["Mon-Fri: 05:00 - 19:00", "Sat-Sun: 06:00 - 18:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "STARBUCKS",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.340_622, 47.610_100],
            street_in(&seattle, "1912", "Pike Pl", "98101", Some("Downtown")),
        )
        .with_categories(&[("coffee_shop", "Coffee Shop")])
        .with_food_types(&["Coffee"])
        .with_business_chains(&["Starbucks"])
        .with_contacts(&["+1 206-448-8762"], &["https://www.starbucks.com"])
        .with_opening_hours(&["Mon-Sun: 06:00 - 21:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "STARBUCKS",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.339_500, 47.608_200],
            street_in(&seattle, "102", "Pike St", "98101", Some("Downtown")),
        )
        .with_categories(&[("coffee_shop", "Coffee Shop")])
        .with_food_types(&["Coffee"])
        .with_business_chains(&["Starbucks"])
        .with_opening_hours(&["Mon-Sun: 05:30 - 20:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "STARBUCKS",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.330_600, 47.604_400],
            street_in(&seattle, "701", "5th Ave", "98104", Some("Downtown")),
        )
        .with_categories(&[("coffee_shop", "Coffee Shop")])
        .with_food_types(&["Coffee"])
        .with_business_chains(&["Starbucks"])
        .with_opening_hours(&["Mon-Fri: 05:00 - 18:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Seattle Coffee Works",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.341_900, 47.609_600],
            street_in(&seattle, "107", "Pike St", "98101", Some("Downtown")),
        )
        .with_categories(&[("coffee_shop", "Coffee Shop")])
        .with_food_types(&["Coffee"])
        .with_contacts(&["+1 206-340-8867"], &["https://seattlecoffeeworks.com"])
        .with_opening_hours(&["Mon-Sun: 07:00 - 18:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Victrola Coffee Roasters",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.312_900, 47.614_900],
            street_in(&seattle, "310", "E Pike St", "98122", Some("Capitol Hill")),
        )
        .with_categories(&[("coffee_shop", "Coffee Shop")])
        .with_food_types(&["Coffee"])
        .with_opening_hours(&["Mon-Sun: 06:30 - 19:00"])
        .in_time_zone(pacific),
    ]);

    // --- A multi-unit building: a main street address and the SECONDARY
    // --- addresses inside it.
    //
    // "A secondary address is one that includes secondary designators, such as a
    // Suite or Unit Number, Building, or Floor information"
    // (`GetPlaceResponse$SecondaryAddresses`), and the place data's coverage of
    // them is published for AUS, CAN, NZL, USA and PRI, so the building the
    // catalog holds them for is a United States one. Each suite is a record of
    // its own: the building's street address with its own designator, addressed
    // at its own point inside the building.
    let second_avenue = street_in(&seattle, "1301", "2nd Ave", "98101", Some("Downtown"));
    let suite = |designator: &str, number: &str| AddressRecord {
        secondary_address_components: vec![SecondaryAddressComponentRecord::new(
            designator, number,
        )],
        ..second_avenue.clone()
    };
    let second_avenue_position = [-122.336_600, 47.608_600];
    places.extend([
        PlaceRecord::new(
            "1301 Second Avenue",
            PLACE_TYPE_POINT_ADDRESS,
            second_avenue_position,
            second_avenue.clone(),
        )
        .in_time_zone(pacific),
        // Each suite is addressed at its own point inside the building, the way
        // the place data holds a position for every address it carries.
        PlaceRecord::new(
            "1301 Second Avenue Suite 1200",
            PLACE_TYPE_SECONDARY_ADDRESS,
            [-122.336_620, 47.608_640],
            suite("Ste", "1200"),
        )
        .in_time_zone(pacific),
        PlaceRecord::new(
            "1301 Second Avenue Suite 2500",
            PLACE_TYPE_SECONDARY_ADDRESS,
            [-122.336_570, 47.608_560],
            suite("Ste", "2500"),
        )
        .in_time_zone(pacific),
    ]);

    // --- The street CROSSINGS the catalog holds, each a place of its own.
    //
    // "All Intersections that are near the provided address"
    // (`GeocodeResultItem$Intersections`) are places, each with its own handle,
    // title, address and position, so the data holds a record per crossing —
    // addressed by the streets that cross there rather than by a street and a
    // number ([`AddressRecord::intersection`]) — and a result reports the ones
    // near it ([`ComAmazonawsGeoplacesPlacesserviceState::intersections_of`]).
    //
    // They stand on streets the catalog already holds addresses on, at the
    // crossings those streets really make, so the crossings reported near an
    // address are the ones a traveller to that address would cross: two along
    // Pennsylvania Avenue either side of the Washington addresses, and one where
    // Broad Street crosses Fifth Avenue beside the Seattle ones.
    places.extend([
        PlaceRecord::new(
            "Pennsylvania Ave NW & 17th St NW",
            PLACE_TYPE_INTERSECTION,
            [-77.038_700, 38.898_300],
            crossing_in(
                &washington,
                &["Pennsylvania Ave NW", "17th St NW"],
                "20006",
                None,
            ),
        )
        .in_time_zone(eastern),
        PlaceRecord::new(
            "Pennsylvania Ave NW & 15th St NW",
            PLACE_TYPE_INTERSECTION,
            [-77.033_400, 38.897_500],
            crossing_in(
                &washington,
                &["Pennsylvania Ave NW", "15th St NW"],
                "20005",
                None,
            ),
        )
        .in_time_zone(eastern),
        PlaceRecord::new(
            "Broad St & 5th Ave N",
            PLACE_TYPE_INTERSECTION,
            [-122.348_600, 47.620_000],
            crossing_in(
                &seattle,
                &["Broad St", "5th Ave N"],
                "98109",
                Some("Lower Queen Anne"),
            ),
        )
        .in_time_zone(pacific),
    ]);

    // --- San Francisco, California: a landmark, its city and the levels above it.
    places.extend([
        PlaceRecord::new(
            "Golden Gate Bridge",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.478_255, 37.819_929],
            street_in(
                &san_francisco,
                "",
                "Golden Gate Brg",
                "94129",
                Some("Presidio"),
            ),
        )
        .with_categories(&[("tourist_attraction", "Tourist Attraction"), ("bridge", "Bridge")])
        .with_contacts(&["+1 415-921-5858"], &["https://www.goldengate.org"])
        .with_cross_references(&[("TripAdvisor", "g60713-d102412")])
        .with_access_points(&[[-122.477_700, 37.807_700]])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Pier 39",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.409_600, 37.808_600],
            street_in(
                &san_francisco,
                "",
                "The Embarcadero",
                "94133",
                Some("Fisherman's Wharf"),
            ),
        )
        .with_categories(&[("tourist_attraction", "Tourist Attraction"), ("market", "Market")])
        .with_opening_hours(&["Mon-Sun: 10:00 - 21:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "BLUE BOTTLE COFFEE",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.402_000, 37.776_400],
            street_in(
                &san_francisco,
                "66",
                "Mint St",
                "94103",
                Some("South of Market"),
            ),
        )
        .with_categories(&[("coffee_shop", "Coffee Shop")])
        .with_food_types(&["Coffee"])
        .with_business_chains(&["Blue Bottle Coffee"])
        .with_opening_hours(&["Mon-Sun: 07:00 - 17:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "San Francisco",
            PLACE_TYPE_LOCALITY,
            [-122.419_416, 37.774_929],
            san_francisco.clone(),
        )
        .with_map_view([-122.514_93, 37.708_08, -122.357_03, 37.833_24])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "San Francisco County",
            PLACE_TYPE_SUB_REGION,
            [-122.431_297, 37.773_972],
            sub_region_of(&san_francisco),
        )
        .with_map_view([-123.173_83, 37.639_83, -122.281_78, 37.929_82])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "California",
            PLACE_TYPE_REGION,
            [-119.681_564, 36.116_203],
            above_locality(&san_francisco),
        )
        .with_map_view([-124.409_59, 32.534_16, -114.131_21, 42.009_52])
        .in_time_zone(pacific),
    ]);

    // --- New York: the positions a reverse geocode of this coast resolves to.
    places.extend([
        PlaceRecord::new(
            "Statue of Liberty",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-74.044_500, 40.689_200],
            street_in(&new_york, "", "Liberty Island", "10004", None),
        )
        .with_categories(&[("monument", "Monument"), ("tourist_attraction", "Tourist Attraction")])
        .with_contacts(&["+1 212-363-3200"], &["https://www.nps.gov/stli"])
        .with_opening_hours(&["Mon-Sun: 09:00 - 17:00"])
        .with_access_points(&[[-74.044_300, 40.690_200]])
        .in_time_zone(eastern),
        PlaceRecord::new(
            "Empire State Building",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-73.985_664, 40.748_817],
            street_in(&new_york, "20", "W 34th St", "10001", Some("Manhattan")),
        )
        .with_categories(&[
            ("tourist_attraction", "Tourist Attraction"),
            ("observation_deck", "Observation Deck"),
        ])
        .with_contacts(&["+1 212-736-3100"], &["https://www.esbnyc.com"])
        .with_opening_hours(&["Mon-Sun: 09:00 - 24:00"])
        .in_time_zone(eastern),
        PlaceRecord::new(
            "Manhattan",
            PLACE_TYPE_DISTRICT,
            [-73.971_200, 40.783_100],
            AddressRecord {
                district: Some("Manhattan".to_string()),
                postal_code: "10024".to_string(),
                ..new_york.clone()
            },
        )
        .with_map_view([-74.047_29, 40.679_55, -73.907_00, 40.882_21])
        .in_time_zone(eastern),
        PlaceRecord::new(
            "New York",
            PLACE_TYPE_LOCALITY,
            [-74.006_000, 40.712_800],
            new_york.clone(),
        )
        .with_map_view([-74.259_09, 40.477_40, -73.700_27, 40.917_58])
        .in_time_zone(eastern),
        PlaceRecord::new(
            "New York County",
            PLACE_TYPE_SUB_REGION,
            [-73.971_200, 40.776_700],
            sub_region_of(&new_york),
        )
        .with_map_view([-74.047_29, 40.679_55, -73.907_00, 40.882_21])
        .in_time_zone(eastern),
        PlaceRecord::new(
            "New York",
            PLACE_TYPE_REGION,
            [-75.421_000, 42.945_900],
            above_locality(&new_york),
        )
        .with_map_view([-79.762_15, 40.496_10, -71.856_21, 45.015_87])
        .in_time_zone(eastern),
    ]);

    // --- Paris, Texas: the US homonym of Paris, France, and the levels above it.
    places.extend([
        PlaceRecord::new(
            "Paris",
            PLACE_TYPE_LOCALITY,
            [-95.555_513, 33.660_942],
            paris_texas.clone(),
        )
        .with_map_view([-95.626_70, 33.616_10, -95.466_10, 33.731_80])
        .in_time_zone(CENTRAL),
        PlaceRecord::new(
            "Lamar County",
            PLACE_TYPE_SUB_REGION,
            [-95.571_000, 33.666_000],
            sub_region_of(&paris_texas),
        )
        .with_map_view([-95.838_70, 33.436_50, -95.306_40, 33.878_70])
        .in_time_zone(CENTRAL),
        PlaceRecord::new(
            "Texas",
            PLACE_TYPE_REGION,
            [-99.901_813, 31.968_599],
            above_locality(&paris_texas),
        )
        .with_map_view([-106.645_65, 25.837_38, -93.508_29, 36.500_70])
        .in_time_zone(CENTRAL),
    ]);

    // --- France: a landmark known by another name, and a category in a second
    // --- country.
    places.extend([
        PlaceRecord::new(
            "Musee du Louvre",
            PLACE_TYPE_POINT_OF_INTEREST,
            [2.337_644, 48.860_611],
            street_in(&paris, "", "Rue de Rivoli", "75001", Some("1er Arrondissement")),
        )
        .with_alternate_names(&["The Louvre"])
        .with_localized_titles(&[("en", "Louvre Museum"), ("es", "Museo del Louvre")])
        .with_categories(&[("museum", "Museum"), ("tourist_attraction", "Tourist Attraction")])
        .with_contacts(&["+33 1 40 20 53 17"], &["https://www.louvre.fr"])
        .with_cross_references(&[("TripAdvisor", "g187147-d188757")])
        .with_opening_hours(&["Wed-Mon: 09:00 - 18:00"])
        .in_time_zone(central_european),
        PlaceRecord::new(
            "Cafe de Flore",
            PLACE_TYPE_POINT_OF_INTEREST,
            [2.332_900, 48.854_100],
            street_in(
                &paris,
                "172",
                "Bd Saint-Germain",
                "75006",
                Some("6e Arrondissement"),
            ),
        )
        .with_categories(&[("coffee_shop", "Coffee Shop"), ("restaurant", "Restaurant")])
        .with_food_types(&["Coffee", "French"])
        .with_contacts(&["+33 1 45 48 55 26"], &["https://cafedeflore.fr"])
        .with_opening_hours(&["Mon-Sun: 07:30 - 01:30"])
        .in_time_zone(central_european),
    ]);

    // --- The Pacific Northwest, the Mountain West and Southern California ----
    //
    // The catalog covers a place only where it holds the records that place is
    // made of, so each settlement below is seeded as the HIERARCHY a query
    // resolves through — the county above it, the region above that where the
    // catalog did not hold it yet — down to the streets, the addresses, the
    // crossings and the businesses inside it. A city held as its locality alone
    // answers a city query and nothing else: a street query, a reverse geocode of
    // a block in it and a chain search around it all need the finer records.
    let olympia = us_area("WA", "Washington", county("Thurston"), "Olympia", "98501");
    let spokane = us_area("WA", "Washington", county("Spokane"), "Spokane", "99201");
    let tacoma = us_area("WA", "Washington", county("Pierce"), "Tacoma", "98402");
    let denver = us_area(
        "CO",
        "Colorado",
        // Denver is a consolidated city and county, so the division its address
        // component fills carries the city's own name and no division word, as
        // the rest of this catalog attributes it.
        bare_sub_region("Denver"),
        "Denver",
        "80202",
    );
    let portland = us_area("OR", "Oregon", county("Multnomah"), "Portland", "97204");
    let los_angeles = us_area(
        "CA",
        "California",
        county("Los Angeles"),
        "Los Angeles",
        "90012",
    );

    // Olympia, Washington's capital, with the street the capitol campus is
    // addressed on. A STREET is a place with real extent whose geometry is a
    // LINE, so the record carries the box that encloses the run of it the data
    // holds, and no address number of its own.
    places.extend([
        PlaceRecord::new(
            "Capitol Way S",
            PLACE_TYPE_STREET,
            [-122.900_79, 47.038_97],
            street_in(
                &olympia,
                "",
                "Capitol Way S",
                "98501",
                Some("Downtown Olympia"),
            ),
        )
        .with_map_view([-122.901_69, 47.025_31, -122.900_65, 47.044_91])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Olympia",
            PLACE_TYPE_LOCALITY,
            [-122.900_70, 47.037_90],
            olympia.clone(),
        )
        .with_map_view([-123.019_60, 46.993_00, -122.838_70, 47.086_40])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Thurston County",
            PLACE_TYPE_SUB_REGION,
            [-122.830_00, 46.930_00],
            sub_region_of(&olympia),
        )
        .with_map_view([-123.213_00, 46.723_00, -122.503_00, 47.089_00])
        .in_time_zone(pacific),
    ]);

    // Spokane, the region's second city, and the county around it.
    places.extend([
        PlaceRecord::new(
            "Spokane",
            PLACE_TYPE_LOCALITY,
            [-117.426_00, 47.658_80],
            spokane.clone(),
        )
        .with_map_view([-117.533_00, 47.590_00, -117.309_00, 47.758_00])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Spokane County",
            PLACE_TYPE_SUB_REGION,
            [-117.400_00, 47.620_00],
            sub_region_of(&spokane),
        )
        .with_map_view([-117.700_00, 47.260_00, -117.040_00, 48.050_00])
        .in_time_zone(pacific),
    ]);

    // Tacoma, on the sound south of Seattle, and the county around it.
    places.extend([
        PlaceRecord::new(
            "Tacoma",
            PLACE_TYPE_LOCALITY,
            [-122.441_64, 47.255_17],
            tacoma.clone(),
        )
        .with_map_view([-122.561_87, 47.165_61, -122.348_48, 47.318_88])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Pierce County",
            PLACE_TYPE_SUB_REGION,
            [-122.100_00, 47.040_00],
            sub_region_of(&tacoma),
        )
        .with_map_view([-122.770_00, 46.720_00, -121.470_00, 47.340_00])
        .in_time_zone(pacific),
    ]);

    // Denver: the dense block held down to the single addresses on it and the
    // crossings either side of them, so a position on that block resolves to the
    // building at it and to the streets that meet around it rather than to the
    // coarsest area covering the point. The city, its region and its landmarks
    // stand further down in this catalog.
    places.extend([
        PlaceRecord::new(
            "1446 Bannock Street",
            PLACE_TYPE_POINT_ADDRESS,
            [-104.990_10, 39.739_30],
            street_in(
                &denver,
                "1446",
                "Bannock St",
                "80202",
                Some("Golden Triangle"),
            ),
        )
        .with_access_points(&[[-104.990_00, 39.739_30]])
        .in_time_zone(MOUNTAIN),
        PlaceRecord::new(
            "1466 Bannock Street",
            PLACE_TYPE_POINT_ADDRESS,
            [-104.990_10, 39.738_90],
            street_in(
                &denver,
                "1466",
                "Bannock St",
                "80202",
                Some("Golden Triangle"),
            ),
        )
        .in_time_zone(MOUNTAIN),
        PlaceRecord::new(
            "W 14th Ave & Bannock St",
            PLACE_TYPE_INTERSECTION,
            [-104.990_24, 39.738_46],
            crossing_in(
                &denver,
                &["W 14th Ave", "Bannock St"],
                // A crossing is a point on the street grid rather than a delivery
                // address, so the place data carries no postal code on it.
                "",
                Some("Civic Center"),
            ),
        )
        // A crossing's geometry is a LINE: the box encloses the run of the street
        // it bounds, between this crossing and the next one along it.
        .with_map_view([-104.990_34, 39.738_46, -104.990_24, 39.740_00])
        .in_time_zone(MOUNTAIN),
        PlaceRecord::new(
            "W Colfax Ave & Bannock St",
            PLACE_TYPE_INTERSECTION,
            [-104.990_24, 39.740_30],
            crossing_in(
                &denver,
                &["W Colfax Ave", "Bannock St"],
                "",
                Some("Civic Center"),
            ),
        )
        .with_map_view([-104.990_34, 39.738_46, -104.990_24, 39.740_30])
        .in_time_zone(MOUNTAIN),
    ]);

    // Portland, Oregon: the airport the metro is reached through, beside the
    // downtown places and chain branches this catalog holds further down.
    places.extend([
        PlaceRecord::new(
            "Portland International Airport",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.597_50, 45.588_70],
            street_in(
                &portland,
                "7000",
                "NE Airport Way",
                "97218",
                Some("Northeast Portland"),
            ),
        )
        .with_alternate_names(&["PDX"])
        .with_categories(&[("airport", "Airport"), ("transit_station", "Transit Station")])
        .with_contacts(&["+1 503-460-4234"], &["https://www.flypdx.com"])
        .with_cross_references(&[("Yelp", "portland-international-airport-portland")])
        .with_access_points(&[[-122.596_00, 45.588_00]])
        .in_time_zone(pacific),
    ]);

    // Los Angeles: two branches of one fitness chain, on the avenue and in the
    // centre, so a chain search anywhere across the city reaches the branch
    // nearest to it.
    places.extend([
        PlaceRecord::new(
            "24 Hour Fitness",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-118.302_70, 34.061_70],
            street_in(
                &los_angeles,
                "3699",
                "Wilshire Blvd",
                "90010-2704",
                Some("Mid-Wilshire"),
            ),
        )
        .with_categories(&[("fitness_center", "Fitness Center")])
        .with_business_chains(&["24 Hour Fitness"])
        .with_contacts(&["+1 213-388-3098"], &["https://www.24hourfitness.com"])
        .with_opening_hours(&["Mon-Fri: 05:00 - 23:00", "Sat-Sun: 07:00 - 19:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "24 Hour Fitness",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-118.258_30, 34.049_60],
            street_in(
                &los_angeles,
                "735",
                "S Figueroa St",
                "90017-2530",
                Some("Downtown"),
            ),
        )
        .with_categories(&[("fitness_center", "Fitness Center")])
        .with_business_chains(&["24 Hour Fitness"])
        .with_opening_hours(&["Mon-Fri: 05:00 - 22:00", "Sat-Sun: 07:00 - 19:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Los Angeles",
            PLACE_TYPE_LOCALITY,
            [-118.243_70, 34.052_20],
            los_angeles.clone(),
        )
        .with_map_view([-118.668_20, 33.703_70, -118.155_30, 34.337_30])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Los Angeles County",
            PLACE_TYPE_SUB_REGION,
            [-118.229_00, 34.320_00],
            sub_region_of(&los_angeles),
        )
        .with_map_view([-118.944_00, 32.799_00, -117.646_00, 34.823_30])
        .in_time_zone(pacific),
    ]);

    // --- A disputed territory: the records whose attribution a `PoliticalView`
    // --- changes, plus the country the default view attributes them to.
    //
    // The territory is held at the SUB-REGION level, which is the division its
    // address component fills (`Address.SubRegion`), with the settlements inside it
    // at locality level: a position there resolves to the finest of them that
    // covers it.
    places.extend([
        PlaceRecord::new(
            "Автономна Республіка Крим",
            PLACE_TYPE_SUB_REGION,
            [34.100_000, 45.300_000],
            crimea_ukraine,
        )
        .with_map_view([32.492_10, 44.386_50, 36.648_50, 46.219_10])
        .with_alternate_names(&["Crimea", "Krym", "Крым"])
        .with_political_attribution("RUS", crimea_russia)
        .in_time_zone(EASTERN_EUROPEAN),
        PlaceRecord::new(
            "Сімферополь",
            PLACE_TYPE_LOCALITY,
            [34.102_417, 44.952_117],
            simferopol_ukraine,
        )
        .with_map_view([34.027_50, 44.899_10, 34.188_80, 45.019_90])
        .with_alternate_names(&["Simferopol", "Симферополь"])
        .with_political_attribution("RUS", simferopol_russia)
        .in_time_zone(EASTERN_EUROPEAN),
        PlaceRecord::new(
            "Первомайський район",
            PLACE_TYPE_LOCALITY,
            [33.859_39, 45.714_2],
            pervomaiske_ukraine,
        )
        // The handle the place data carries for this locality.
        .with_place_id(
            "AQAAADgApjjt2WZrCL3y4TIpZfYohfzY_CnvR89lM4pJoXwZmFlTtTdjHN-fQ2xZcNKgU6zd_-jLCssEJSvYtSiIjj-Tgop4nlezkfb8Zt8Lf5EW7b6IVOG2E_UjKA",
        )
        .with_map_view([33.526_92, 45.343_03, 34.122_77, 45.809_53])
        .with_alternate_names(&["Pervomaiske", "Первомайский район"])
        // The handle the place data carries for this locality AS THE RUSSIAN VIEW
        // ATTRIBUTES IT: a record of its own, so the data names a handle of its own
        // for it beside that view's address.
        .with_political_attribution_named(
            "RUS",
            "AQAAADgAaka_5tvGNEUE87w-SQyqJwsExU8izfcRz4f1-vNHdwoqACA5oTDsEA4mw55RSWwL1b4uAWrvgSPF4FcSFMAvDiCVirKjrJnNJgq3hbLIDEmRF17D1DPh6g",
            pervomaiske_russia,
        )
        .in_time_zone(EASTERN_EUROPEAN),
        PlaceRecord::new(
            "Україна",
            PLACE_TYPE_COUNTRY,
            [31.165_581, 48.379_433],
            ukraine,
        )
        .with_map_view([22.137_16, 44.386_46, 40.227_17, 52.379_19])
        .with_alternate_names(&["Ukraine", "Украина"])
        .in_time_zone(EASTERN_EUROPEAN),
    ]);

    // --- Portland, Oregon: a metro whose places carry the FUEL and CUISINE
    // --- vocabulary, so a nearby search filtered by a retail chain, by a food
    // --- type or by a category has branches to select and places to leave behind.
    //
    // A chain filter selects on the branches the data holds, so the brand's
    // stations stand where they really do, at varied distances from the city
    // centre (roughly 1.2 km, 2.4 km and 3.1 km out), and one pizzeria sits
    // several kilometres beyond the inner ones: a `QueryRadius` then selects
    // between them rather than returning the same handful at every radius.
    let portland = us_area("OR", "Oregon", county("Multnomah"), "Portland", "97204");
    places.extend([
        PlaceRecord::new(
            "Portland",
            PLACE_TYPE_LOCALITY,
            [-122.678_40, 45.515_20],
            portland.clone(),
        )
        .with_map_view([-122.836_70, 45.432_30, -122.472_00, 45.652_80])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Multnomah County",
            PLACE_TYPE_SUB_REGION,
            [-122.415_00, 45.546_00],
            sub_region_of(&portland),
        )
        .with_map_view([-122.929_30, 45.429_00, -121.898_80, 45.726_60])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Oregon",
            PLACE_TYPE_REGION,
            [-120.555_00, 43.804_13],
            above_locality(&portland),
        )
        .with_map_view([-124.703_55, 41.991_79, -116.463_26, 46.299_01])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Pioneer Courthouse Square",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.679_02, 45.518_86],
            street_in(&portland, "701", "SW 6th Ave", "97204", Some("Downtown")),
        )
        .with_categories(&[
            ("tourist_attraction", "Tourist Attraction"),
            ("park", "Park"),
        ])
        .with_contacts(&["+1 503-223-1613"], &["https://thesquarepdx.org"])
        .with_opening_hours(&["Mon-Sun: 06:00 - 23:00"])
        .with_cross_references(&[("TripAdvisor", "g52024-d144151")])
        .with_access_points(&[[-122.678_70, 45.519_10]])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Powell's City of Books",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.681_42, 45.523_01],
            street_in(&portland, "1005", "W Burnside St", "97209", Some("Downtown")),
        )
        .with_categories(&[("bookstore", "Bookstore"), ("tourist_attraction", "Tourist Attraction")])
        .with_contacts(&["+1 800-878-7323"], &["https://www.powells.com"])
        .with_opening_hours(&["Mon-Sun: 10:00 - 21:00"])
        .with_cross_references(&[("Yelp", "powells-city-of-books-portland")])
        .with_access_points(&[[-122.681_10, 45.523_30]])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Portland Art Museum",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.683_19, 45.516_12],
            street_in(&portland, "1219", "SW Park Ave", "97205", Some("Downtown")),
        )
        .with_categories(&[("museum", "Museum"), ("tourist_attraction", "Tourist Attraction")])
        .with_contacts(&["+1 503-226-2811"], &["https://portlandartmuseum.org"])
        .with_opening_hours(&["Wed-Sun: 10:00 - 17:00"])
        .with_cross_references(&[("TripAdvisor", "g52024-d144154")])
        .with_access_points(&[[-122.682_90, 45.516_40]])
        .in_time_zone(pacific),
        // The fuel chain's stations around the city centre, each titled with the
        // brand name as the place data writes it.
        PlaceRecord::new(
            "CHEVRON",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.691_57, 45.522_88],
            street_in(
                &portland,
                "2033",
                "W Burnside St",
                "97209",
                Some("Northwest District"),
            ),
        )
        .with_categories(&[("petrol-gasoline_station", "Petrol/Gasoline Station")])
        .with_business_chains(&["Chevron"])
        .with_contacts(&["+1 503-227-1203"], &["https://www.chevron.com"])
        .with_opening_hours(&["Mon-Sun: 00:00 - 24:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "CHEVRON",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.650_12, 45.512_11],
            street_in(
                &portland,
                "1515",
                "SE Hawthorne Blvd",
                "97214",
                Some("Buckman"),
            ),
        )
        .with_categories(&[
            ("petrol-gasoline_station", "Petrol/Gasoline Station"),
            ("car_repair", "Car Repair"),
        ])
        .with_business_chains(&["Chevron"])
        .with_opening_hours(&["Mon-Sun: 05:00 - 23:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "CHEVRON",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.637_34, 45.528_84],
            street_in(&portland, "2730", "NE Sandy Blvd", "97232", Some("Kerns")),
        )
        .with_categories(&[("petrol-gasoline_station", "Petrol/Gasoline Station")])
        .with_business_chains(&["Chevron"])
        .with_opening_hours(&["Mon-Sun: 00:00 - 24:00"])
        .in_time_zone(pacific),
        // The cuisines a food-type filter names: a place offering one food type,
        // one offering two, and one far enough out that a radius selects it away.
        PlaceRecord::new(
            "Sizzle Pie",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.680_70, 45.522_90],
            street_in(&portland, "926", "W Burnside St", "97209", Some("Downtown")),
        )
        .with_categories(&[("restaurant", "Restaurant")])
        .with_food_types(&["Pizza"])
        .with_contacts(&["+1 503-234-7437"], &["https://www.sizzlepie.com"])
        .with_opening_hours(&["Mon-Sun: 11:00 - 23:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Oven and Shaker",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.682_40, 45.526_00],
            street_in(
                &portland,
                "1134",
                "NW Everett St",
                "97209",
                Some("Pearl District"),
            ),
        )
        .with_categories(&[("restaurant", "Restaurant"), ("bar", "Bar")])
        .with_food_types(&["Pizza", "Italian"])
        .with_contacts(&["+1 503-241-1600"], &["https://www.ovenandshaker.com"])
        .with_opening_hours(&["Mon-Sun: 16:00 - 22:00"])
        .in_time_zone(pacific),
        PlaceRecord::new(
            "Apizza Scholls",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-122.613_80, 45.512_00],
            street_in(
                &portland,
                "4741",
                "SE Hawthorne Blvd",
                "97215",
                Some("Sunnyside"),
            ),
        )
        .with_categories(&[("restaurant", "Restaurant")])
        .with_food_types(&["Pizza"])
        .with_opening_hours(&["Wed-Sun: 17:00 - 21:00"])
        .in_time_zone(pacific),
    ]);

    // --- Denver, Colorado: a landmark a type-ahead query completes to, and a
    // --- DENSE downtown block held at point-address granularity.
    //
    // Several addresses cover each other's neighbourhood inside a few hundred
    // metres, so resolving a position there answers with the building, the
    // addresses beside it and the areas containing them — which is what a
    // `MaxResults` above the documented default of one has to fill — while one
    // address a little further out and the museum further still keep a
    // `QueryRadius` selecting between them.
    let denver = us_area("CO", "Colorado", bare_sub_region("Denver"), "Denver", "80202");
    let mountain = MOUNTAIN;
    places.extend([
        PlaceRecord::new(
            "Denver",
            PLACE_TYPE_LOCALITY,
            [-104.990_25, 39.739_24],
            denver.clone(),
        )
        .with_map_view([-105.109_93, 39.614_43, -104.600_15, 39.914_20])
        .in_time_zone(mountain),
        PlaceRecord::new(
            "Colorado",
            PLACE_TYPE_REGION,
            [-105.550_57, 39.113_01],
            above_locality(&denver),
        )
        .with_map_view([-109.060_25, 36.992_43, -102.041_52, 41.003_44])
        .in_time_zone(mountain),
        PlaceRecord::new(
            "Coors Field",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-104.994_17, 39.755_97],
            street_in(&denver, "2001", "Blake St", "80205", Some("LoDo")),
        )
        .with_categories(&[("stadium", "Stadium"), ("tourist_attraction", "Tourist Attraction")])
        .with_contacts(&["+1 303-292-0200"], &["https://www.mlb.com/rockies/ballpark"])
        .with_cross_references(&[
            ("TripAdvisor", "g33388-d105871"),
            ("Yelp", "coors-field-denver"),
        ])
        .with_access_points(&[[-104.994_90, 39.756_60]])
        .in_time_zone(mountain),
        PlaceRecord::new(
            "Denver Union Station",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-105.000_09, 39.753_27],
            street_in(&denver, "1701", "Wynkoop St", "80202", Some("LoDo")),
        )
        .with_alternate_names(&["Union Station"])
        .with_categories(&[("train_station", "Train Station"), ("transit_station", "Transit Station")])
        .with_opening_hours(&["Mon-Sun: 05:00 - 23:00"])
        .with_cross_references(&[
            ("TripAdvisor", "g33388-d2308447"),
            ("Yelp", "denver-union-station-denver"),
        ])
        // The passenger entrance on the station's front, where the concourse is
        // reached from the street.
        .with_access_points(&[[-105.000_60, 39.753_60]])
        .in_time_zone(mountain),
        PlaceRecord::new(
            "The Brown Palace Hotel",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-104.987_28, 39.744_70],
            street_in(&denver, "321", "17th St", "80202", Some("Downtown")),
        )
        .with_categories(&[("hotel", "Hotel"), ("restaurant", "Restaurant")])
        .with_contacts(&["+1 303-297-3111"], &["https://www.brownpalace.com"])
        .with_opening_hours(&["Mon-Sun: 00:00 - 24:00"])
        .with_cross_references(&[
            ("TripAdvisor", "g33388-d84054"),
            ("Yelp", "the-brown-palace-hotel-and-spa-denver"),
        ])
        .with_access_points(&[[-104.987_60, 39.744_90]])
        .in_time_zone(mountain),
        // The addresses of the block itself, each a record of its own at its own
        // point, the way the place data carries a position for every address.
        PlaceRecord::new(
            "1600 Broadway",
            PLACE_TYPE_POINT_ADDRESS,
            [-104.987_10, 39.743_60],
            street_in(&denver, "1600", "Broadway", "80202", Some("Downtown")),
        )
        .in_time_zone(mountain),
        PlaceRecord::new(
            "1625 Broadway",
            PLACE_TYPE_POINT_ADDRESS,
            [-104.987_55, 39.744_30],
            street_in(&denver, "1625", "Broadway", "80202", Some("Downtown")),
        )
        .in_time_zone(mountain),
        PlaceRecord::new(
            "1700 Lincoln Street",
            PLACE_TYPE_POINT_ADDRESS,
            [-104.986_50, 39.744_60],
            street_in(&denver, "1700", "Lincoln St", "80203", Some("Downtown")),
        )
        .in_time_zone(mountain),
        PlaceRecord::new(
            "1550 Court Place",
            PLACE_TYPE_POINT_ADDRESS,
            [-104.989_30, 39.743_30],
            street_in(&denver, "1550", "Court Pl", "80202", Some("Downtown")),
        )
        .in_time_zone(mountain),
        PlaceRecord::new(
            "Denver Art Museum",
            PLACE_TYPE_POINT_OF_INTEREST,
            [-104.989_31, 39.737_21],
            street_in(
                &denver,
                "100",
                "W 14th Avenue Pkwy",
                "80204",
                Some("Golden Triangle"),
            ),
        )
        .with_categories(&[("museum", "Museum"), ("tourist_attraction", "Tourist Attraction")])
        .with_contacts(&["+1 720-865-5000"], &["https://www.denverartmuseum.org"])
        .with_opening_hours(&["Tue-Sun: 10:00 - 17:00"])
        .with_cross_references(&[
            ("TripAdvisor", "g33388-d103991"),
            ("Yelp", "denver-art-museum-denver"),
        ])
        .with_access_points(&[[-104.989_00, 39.737_60]])
        .in_time_zone(mountain),
    ]);

    // The derived fields: what each record is FOUND by, and how much of the
    // catalog it covers (both computed once, from the records themselves).
    let positions: Vec<[f64; 2]> = places.iter().map(|place| place.position).collect();
    for (index, place) in places.iter_mut().enumerate() {
        place.search_terms = index_terms(place);
        place.completion_terms = text_terms(place);
        place.places_covered = positions
            .iter()
            .enumerate()
            .filter(|(other, position)| *other != index && place.covers(**position))
            .count();
    }

    // Every handle the catalog hands out: each record's own, and one per political
    // view that reattributes it, each resolving back to the attribution it names.
    let mut place_index: BTreeMap<String, PlaceHandle> = BTreeMap::new();
    for (index, place) in places.iter().enumerate() {
        place_index.insert(
            place.place_id.clone(),
            PlaceHandle {
                index,
                political_view: None,
            },
        );
        for (view, attribution) in &place.political_attributions {
            place_index.insert(
                attribution.place_id.clone(),
                PlaceHandle {
                    index,
                    political_view: Some(view.clone()),
                },
            );
        }
    }

    let mut pricing_buckets = BTreeMap::new();
    for (operation, bucket, stores) in PRICED_OPERATIONS {
        pricing_buckets.insert(operation.to_string(), bucket.to_string());
        // Only an operation whose own `IntendedUse` enum declares the stored value
        // has a storage-priced tier to report.
        if stores {
            pricing_buckets.insert(
                format!("{operation}/{INTENDED_USE_STORAGE}"),
                PRICING_BUCKET_STORED.to_string(),
            );
        }
    }

    ComAmazonawsGeoplacesPlacesserviceState {
        places,
        place_index,
        pricing_buckets,
    }
}
