use cfg_if::cfg_if;
use leptos::prelude::*;
use serde::{Deserialize, Serialize};
use time::{Date, macros::format_description};

cfg_if! {
    if #[cfg(feature = "ssr")] {
        use finql::period_date::PeriodDate;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimeRange {
    All,
    Latest,
    Custom(CustomTimeRange),
    YearToDate,
    MonthToDate,
    Year(i32),
}

#[cfg(feature = "ssr")]
impl TimeRange {
    pub fn to_period_dates(&self) -> (PeriodDate, PeriodDate) {
        let (start, end) = match self {
            TimeRange::All => (PeriodDate::Inception, PeriodDate::Today),
            TimeRange::Latest => (PeriodDate::Today, PeriodDate::Today),
            TimeRange::Custom(CustomTimeRange { start, end }) => {
                (start.to_period_date(), end.to_period_date())
            }
            TimeRange::YearToDate => (PeriodDate::FirstOfCurrentYear, PeriodDate::Today),
            TimeRange::MonthToDate => (PeriodDate::FirstOfCurrentMonth, PeriodDate::Today),
            TimeRange::Year(year) => (
                PeriodDate::FirstOfYear(*year),
                PeriodDate::LastOfYear(*year),
            ),
        };
        (start, end)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomTimeRange {
    pub start: TimeRangePoint,
    pub end: TimeRangePoint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimeRangePoint {
    Inception,
    Today,
    Custom(Date),
}

#[cfg(feature = "ssr")]
impl TimeRangePoint {
    pub fn to_period_date(&self) -> PeriodDate {
        match self {
            TimeRangePoint::Inception => PeriodDate::Inception,
            TimeRangePoint::Today => PeriodDate::Today,
            TimeRangePoint::Custom(date) => PeriodDate::FixedDate(*date),
        }
    }
}

#[component]
pub fn TimeRangeSelector(set_selected: WriteSignal<TimeRange>) -> impl IntoView {
    let (range_type, set_range_type) = signal("All".to_string());
    let (start_point, set_start_point) = signal("Inception".to_string());
    let (end_point, set_end_point) = signal("Today".to_string());
    let (start_date, set_start_date) = signal(String::new());
    let (end_date, set_end_date) = signal(String::new());
    let (year, set_year) = signal(String::new());

    // Update the selected TimeRange when any input changes
    let update_time_range = move || {
        let range = match range_type.get().as_str() {
            "MonthToDate" => TimeRange::MonthToDate,
            "YearToDate" => TimeRange::YearToDate,
            "Year" => {
                let year: i32 = year.get().parse().unwrap_or_default();
                TimeRange::Year(year)
            }
            "All" => TimeRange::All,
            "Latest" => TimeRange::Latest,
            "Custom" => {
                let date_format = format_description!("[year]-[month]-[day]");

                let start = match start_point.get().as_str() {
                    "Inception" => TimeRangePoint::Inception,
                    "Today" => TimeRangePoint::Today,
                    "Custom" => {
                        if let Ok(date) = Date::parse(&start_date.get(), &date_format) {
                            TimeRangePoint::Custom(date)
                        } else {
                            TimeRangePoint::Inception
                        }
                    }
                    _ => TimeRangePoint::Inception,
                };

                let end = match end_point.get().as_str() {
                    "Inception" => TimeRangePoint::Inception,
                    "Today" => TimeRangePoint::Today,
                    "Custom" => {
                        if let Ok(date) = Date::parse(&end_date.get(), &date_format) {
                            TimeRangePoint::Custom(date)
                        } else {
                            TimeRangePoint::Today
                        }
                    }
                    _ => TimeRangePoint::Today,
                };

                TimeRange::Custom(CustomTimeRange { start, end })
            }
            _ => TimeRange::All,
        };
        set_selected.set(range);
    };

    view! {
        <div class="time-range-selector">
            <div class="form-group">
                <label for="range-type">"Time Range Type: "</label>
                <select
                    id="range-type"
                    on:change=move |ev| {
                        set_range_type.set(event_target_value(&ev));
                        update_time_range();
                    }
                    prop:value=move || range_type.get()
                >
                    <option value="MonthToDate">"Month-to-Date"</option>
                    <option value="YearToDate">"Year-to-Date"</option>
                    <option value="Year">"Year"</option>
                    <option value="Latest">"Latest"</option>
                    <option value="Custom">"Custom"</option>
                    <option value="All">"All"</option>
                </select>
            </div>

            {move || {
                if range_type.get() == "Custom" {
                    view! {
                        <div class="custom-range-controls">
                            <div class="form-group">
                                <label for="start-point">"Start: "</label>
                                <select
                                    id="start-point"
                                    on:change=move |ev| {
                                        set_start_point.set(event_target_value(&ev));
                                        update_time_range();
                                    }
                                    prop:value=move || start_point.get()
                                >
                                    <option value="Inception">"Inception"</option>
                                    <option value="Custom">"Custom Date"</option>
                                </select>

                                {move || {
                                    if start_point.get() == "Custom" {
                                        view! {
                                            <input
                                                type="date"
                                                on:input=move |ev| {
                                                    set_start_date.set(event_target_value(&ev));
                                                    update_time_range();
                                                }
                                                prop:value=move || start_date.get()
                                            />
                                        }.into_any()
                                    } else {
                                        ().into_any()
                                    }
                                }}
                            </div>

                            <div class="form-group">
                                <label for="end-point">"End: "</label>
                                <select
                                    id="end-point"
                                    on:change=move |ev| {
                                        set_end_point.set(event_target_value(&ev));
                                        update_time_range();
                                    }
                                    prop:value=move || end_point.get()
                                >
                                    <option value="Today">"Today"</option>
                                    <option value="Custom">"Custom Date"</option>
                                </select>

                                {move || {
                                    if end_point.get() == "Custom" {
                                        view! {
                                            <input
                                                type="date"
                                                on:input=move |ev| {
                                                    set_end_date.set(event_target_value(&ev));
                                                    update_time_range();
                                                }
                                                prop:value=move || end_date.get()
                                            />
                                        }.into_any()
                                    } else {
                                        ().into_any()
                                    }
                                }}
                            </div>
                        </div>
                    }.into_any()
                } else if range_type.get() == "Year" {
                    view! {
                        <div class="custom-range-controls">
                            <input
                                type="number"
                                on:input=move |ev| {
                                    set_year.set(event_target_value(&ev));
                                    update_time_range();
                                }
                                prop:value=move || year.get()
                            />
                        </div>
                    }.into_any()
                } else {
                    ().into_any()
                }
            }}
        </div>
    }
}
