/// sugar for manual construct query params
///
/// similar to Query::new("SELECT 1").with_params(HashMap::<String, Value>::from_iter(
///     [
///         ("$val1".to_string(), 123.into()),
///         ("$val2".to_string(), "asdas".to_string().into()),
///     ]
/// )
///
/// Example:
/// ```no_run
/// use kisloydb::{Query, ydb_params};
///
/// Query::new("SELECT 1").with_params( ydb_params!( "$val1" => 123, "$val2" => "asdas" ));
/// ```
#[macro_export]
macro_rules! ydb_params {
    (
        $($name:expr_2021 => $val:expr_2021 ),+ $(,)?
    ) => {
        std::collections::HashMap::<String, $crate::Value>::from_iter([
            $( ($name.into(), $val.into()), )+
        ])
    };
}

///  Sugar for manual construct structs
///  Example:
/// ```
///  use kisloydb::{Value, ydb_struct};
///  let s_manual = Value::struct_from_fields(vec![
///     ("field1".to_string(), 1.into()),
///     ("field2".to_string(), "test".into()),
///  ]);
///
///  let s_macros = ydb_struct!(
///     "field1" => 1,
///     "field2" => "test"
///  );
///  assert!(s_manual == s_macros)
/// ```
#[macro_export]
macro_rules! ydb_struct {
    (
        $($field_name:expr_2021 => $val:expr_2021),+ $(,)?
    ) => {
        $crate::Value::struct_from_fields(vec![
            $( ($field_name.into(), $val.into()), )+
        ])
    }
}

#[cfg(test)]
mod enum_derive_tests {
    use crate::{Value, YdbEnum, YdbError};

    #[derive(YdbEnum, Clone, Copy, Debug, PartialEq, Eq)]
    #[ydb(crate = "crate", rename_all = "snake_case")]
    enum Status {
        Active,
        #[ydb(rename = "done_ok")]
        Done,
        #[ydb(alias = "in-progress", alias = "IN_PROGRESS")]
        InProgress,
    }

    #[test]
    fn snake_case_and_rename() {
        assert_eq!(Value::from(Status::Active), Value::Text("active".into()));
        assert_eq!(Value::from(Status::Done), Value::Text("done_ok".into()));
        assert_eq!(
            Value::from(Status::InProgress),
            Value::Text("in_progress".into())
        );
        assert_eq!(
            Status::try_from(Value::Text("done_ok".into())).unwrap(),
            Status::Done
        );
        assert_eq!(
            Status::try_from(Value::Text("in-progress".into())).unwrap(),
            Status::InProgress
        );
        assert_eq!(
            Status::try_from(Value::Text("IN_PROGRESS".into())).unwrap(),
            Status::InProgress
        );
    }

    #[derive(YdbEnum, Clone, Copy, Debug, PartialEq, Eq)]
    #[ydb(crate = "crate", rename_all = "camelCase")]
    enum Camel {
        ReadyToGo,
        AlreadyDone,
    }

    #[test]
    fn camel_case() {
        assert_eq!(
            Value::from(Camel::ReadyToGo),
            Value::Text("readyToGo".into())
        );
        assert_eq!(
            Camel::try_from(Value::Text("alreadyDone".into())).unwrap(),
            Camel::AlreadyDone
        );
    }

    #[derive(YdbEnum, Clone, Copy, Debug, PartialEq, Eq)]
    #[ydb(crate = "crate", repr = "int32")]
    enum Code {
        A = 1,
        #[ydb(value = 9)]
        B,
        C,
    }

    #[test]
    fn int32_repr() {
        assert_eq!(Value::from(Code::A), Value::Int32(1));
        assert_eq!(Value::from(Code::B), Value::Int32(9));
        assert_eq!(Value::from(Code::C), Value::Int32(10));
        assert_eq!(Code::try_from(Value::Int32(1)).unwrap(), Code::A);
        assert!(matches!(
            Code::try_from(Value::Int32(2)),
            Err(YdbError::Convert(_))
        ));
    }

    #[test]
    fn optional_text() {
        let wrapped = Value::optional_from(
            Value::Text(String::new()),
            Some(Value::Text("active".into())),
        )
        .unwrap();
        assert_eq!(Status::try_from(wrapped).unwrap(), Status::Active);
    }

    #[derive(YdbEnum, Clone, Copy, Debug, PartialEq, Eq)]
    #[ydb(crate = "crate", rename_all = "SCREAMING_SNAKE_CASE")]
    enum Loud {
        NotReady,
    }

    #[test]
    fn screaming_snake() {
        assert_eq!(Value::from(Loud::NotReady), Value::Text("NOT_READY".into()));
    }
}
